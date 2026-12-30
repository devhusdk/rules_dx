use core::net::IpAddr;
use core::net::Ipv4Addr;
use core::net::Ipv6Addr;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use dx_portable_name::is_reserved_device;
use std::fs;
use std::io::{self, BufRead, BufReader, Read as _, Write as _};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

const READ_TIMEOUT: Duration = Duration::from_secs(5);
const ACCEPT_POLL: Duration = Duration::from_millis(50);
const MAX_LINE: u64 = 8192;
const MAX_HEADERS: usize = 100;
const MAX_DRAIN: u64 = 16 << 20;

#[derive(Debug)]
pub struct Site {
    listener: TcpListener,
    prefix: String,
    root: PathBuf,
}

#[derive(Debug)]
pub struct Handle {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Site {
    #[inline]
    pub fn bind(host: &str, port: u16, root: PathBuf, base: &str) -> io::Result<Self> {
        let listener = TcpListener::bind((host, port))?;
        let trimmed = base.trim_matches('/');
        let prefix = if trimmed.is_empty() {
            "/".to_owned()
        } else {
            format!("/{trimmed}/")
        };
        Ok(Self {
            listener,
            prefix,
            root,
        })
    }

    #[inline]
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    #[inline]
    pub fn serve_until(self, stop: &dyn Fn() -> bool) -> io::Result<()> {
        let root: Arc<Path> = Arc::from(self.root);
        let prefix: Arc<str> = Arc::from(self.prefix);
        self.listener.set_nonblocking(true)?;
        while !stop() {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    drop(stream.set_nonblocking(false));
                    spawn_connection(stream, &root, &prefix);
                }
                Err(_) => thread::sleep(ACCEPT_POLL),
            }
        }
        Ok(())
    }

    #[inline]
    pub fn spawn(self) -> io::Result<Handle> {
        let addr = self.listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            let root: Arc<Path> = Arc::from(self.root);
            let prefix: Arc<str> = Arc::from(self.prefix);
            for stream in self.listener.incoming() {
                if flag.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                spawn_connection(stream, &root, &prefix);
            }
        });
        Ok(Handle {
            addr,
            stop,
            thread: Some(thread),
        })
    }
}

impl Handle {
    #[must_use]
    #[inline]
    pub const fn local_addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for Handle {
    #[inline]
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let wake = SocketAddr::new(loopback_for(&self.addr), self.addr.port());
        drop(TcpStream::connect_timeout(&wake, READ_TIMEOUT));
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

fn loopback_for(addr: &SocketAddr) -> IpAddr {
    if addr.ip().is_unspecified() {
        match addr {
            SocketAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
            SocketAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
        }
    } else {
        addr.ip()
    }
}

fn spawn_connection(stream: TcpStream, root: &Arc<Path>, prefix: &Arc<str>) {
    let root = Arc::clone(root);
    let prefix = Arc::clone(prefix);
    let _unused1 = thread::spawn(move || {
        drop(serve(stream, &root, &prefix));
    });
}

fn serve(mut stream: TcpStream, root: &Path, prefix: &str) -> io::Result<()> {
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let Some(line) = read_head_line(&mut reader)? else {
        return refuse(stream, reader, 400, b"Bad Request");
    };
    if line.is_empty() {
        return Ok(());
    }
    let Ok(request_line) = String::from_utf8(line) else {
        return refuse(stream, reader, 400, b"Bad Request");
    };
    let mut headers = 0;
    loop {
        let Some(header) = read_head_line(&mut reader)? else {
            return refuse(stream, reader, 400, b"Bad Request");
        };
        if header.trim_ascii().is_empty() {
            break;
        }
        headers += 1;
        if headers > MAX_HEADERS {
            return refuse(stream, reader, 400, b"Bad Request");
        }
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or_default();
    if method != "GET" && method != "HEAD" {
        return refuse(stream, reader, 405, b"Method Not Allowed");
    }
    let with_body = method == "GET";
    let target = target.split('#').next().unwrap_or_default();
    let (path, query) = target
        .split_at_checked(target.find('?').unwrap_or(target.len()))
        .unwrap_or((target, ""));
    if prefix.len() > 1 && path == prefix.trim_end_matches('/') {
        return redirect(&mut stream, &format!("{prefix}{query}"));
    }
    let Some(file) = resolve(root, prefix, path) else {
        return reply(&mut stream, 404, "text/plain", b"Not Found", with_body);
    };
    let candidate = if file.is_dir() {
        if !path.ends_with('/') {
            return redirect(&mut stream, &format!("{path}/{query}"));
        }
        file.join("index.html")
    } else {
        file
    };
    let Ok(body) = fs::read(&candidate) else {
        return reply(&mut stream, 404, "text/plain", b"Not Found", with_body);
    };
    reply(&mut stream, 200, content_type(&candidate), &body, with_body)
}

fn refuse(
    mut stream: TcpStream,
    reader: BufReader<TcpStream>,
    status: u16,
    body: &[u8],
) -> io::Result<()> {
    reply(&mut stream, status, "text/plain", body, true)?;
    stream.shutdown(Shutdown::Write)?;
    let _drained = io::copy(&mut reader.take(MAX_DRAIN), &mut io::sink())?;
    Ok(())
}

fn read_head_line(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let read = reader
        .by_ref()
        .take(MAX_LINE)
        .read_until(b'\n', &mut line)?;
    if read as u64 == MAX_LINE && line.last() != Some(&b'\n') {
        return Ok(None);
    }
    Ok(Some(line))
}

fn resolve(root: &Path, prefix: &str, path: &str) -> Option<PathBuf> {
    let decoded = percent_decode(path)?;
    let relative = decoded.strip_prefix(prefix)?;
    if relative.contains(['\\', '\0']) || relative.starts_with('/') {
        return None;
    }
    if relative.is_empty() {
        return Some(root.to_path_buf());
    }
    if relative
        .split('/')
        .any(|name| !names_one_file_on_every_host(name))
    {
        return None;
    }
    let relative = Path::new(relative);
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    Some(root.join(relative))
}

fn names_one_file_on_every_host(name: &str) -> bool {
    name.is_empty()
        || !(name.contains(':') || name.ends_with(['.', ' ']) || is_reserved_device(name))
}

fn percent_decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(core::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "gif" => "image/gif",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "eot" => "application/vnd.ms-fontobject",
        "txt" | "md" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn reply(
    stream: &mut TcpStream,
    status: u16,
    kind: &str,
    body: &[u8],
    with_body: bool,
) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        405 => "Method Not Allowed",
        _ => "Not Found",
    };
    let allow = if status == 405 {
        "Allow: GET, HEAD\r\n"
    } else {
        ""
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\n{allow}Content-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    if with_body {
        stream.write_all(body)?;
    }
    stream.flush()
}

fn redirect(stream: &mut TcpStream, location: &str) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(head.as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::fmt::Write as _;
    use dx_test_scratch::{tempdir, write};

    struct Response {
        body: String,
        head: String,
        status: u16,
    }

    fn fixture() -> impl AsRef<Path> {
        let dir = tempdir("docs-serve");
        write(dir.as_ref(), "index.html", "<h1>home</h1>").unwrap();
        write(dir.as_ref(), "guide/index.html", "<h1>guide</h1>").unwrap();
        write(dir.as_ref(), "guide/my page.html", "spaced").unwrap();
        write(dir.as_ref(), "css/site.css", "body {}").unwrap();
        write(dir.as_ref(), "font/a.woff2", "font").unwrap();
        dir
    }

    fn start(dir: &impl AsRef<Path>, base: &str) -> Handle {
        Site::bind("127.0.0.1", 0, dir.as_ref().to_path_buf(), base)
            .expect("bind")
            .spawn()
            .expect("spawn")
    }

    fn request(handle: &Handle, method: &str, path: &str) -> Response {
        let mut stream = TcpStream::connect(handle.local_addr()).expect("connect");
        write!(stream, "{method} {path} HTTP/1.1\r\nHost: x\r\n\r\n").expect("send");
        let mut raw = Vec::new();
        let _unused2 = stream.read_to_end(&mut raw).expect("read");
        let text = String::from_utf8_lossy(&raw).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").expect("head and body");
        Response {
            status: head
                .split_whitespace()
                .nth(1)
                .expect("status")
                .parse()
                .expect("code"),
            head: head.to_owned(),
            body: body.to_owned(),
        }
    }

    #[test]
    fn root_and_nested_directories_serve_their_index() {
        let dir = fixture();
        let server = start(&dir, "");
        assert_eq!(request(&server, "GET", "/").body, "<h1>home</h1>");
        assert_eq!(request(&server, "GET", "/guide/").body, "<h1>guide</h1>");
        assert_eq!(request(&server, "GET", "/missing.html").status, 404);
    }

    #[test]
    fn directories_without_a_trailing_slash_redirect_to_it() {
        let dir = fixture();
        let server = start(&dir, "/rules_dx/");
        for (path, location) in [
            ("/rules_dx/guide", "/rules_dx/guide/"),
            ("/rules_dx/guide?q=1#top", "/rules_dx/guide/?q=1"),
            ("/rules_dx", "/rules_dx/"),
            ("/rules_dx?q=1", "/rules_dx/?q=1"),
        ] {
            for method in ["GET", "HEAD"] {
                let response = request(&server, method, path);
                assert_eq!(response.status, 302, "{method} {path}");
                assert!(
                    response
                        .head
                        .lines()
                        .any(|line| line == format!("Location: {location}")),
                    "{method} {path}: {}",
                    response.head
                );
                assert_eq!(response.body, "", "{method} {path}");
            }
        }
        assert_eq!(
            request(&server, "GET", "/rules_dx/css/site.css").status,
            200
        );
        assert_eq!(request(&server, "GET", "/rules_dx/missing").status, 404);
        assert_eq!(request(&server, "GET", "/rules_dxx").status, 404);
    }

    #[test]
    fn content_types_follow_the_extension() {
        let dir = fixture();
        let server = start(&dir, "");
        let css = request(&server, "GET", "/css/site.css");
        assert!(css.head.contains("Content-Type: text/css"), "{}", css.head);
        let font = request(&server, "GET", "/font/a.woff2");
        assert!(
            font.head.contains("Content-Type: font/woff2"),
            "{}",
            font.head
        );
        let page = request(&server, "GET", "/?q=1#top");
        assert!(page.head.contains("text/html"), "{}", page.head);
    }

    #[test]
    fn percent_escapes_decode() {
        let dir = fixture();
        let server = start(&dir, "");
        assert_eq!(
            request(&server, "GET", "/guide/my%20page.html").body,
            "spaced"
        );
        assert_eq!(request(&server, "GET", "/guide/%zz").status, 404);
    }

    #[test]
    fn paths_that_leave_the_root_are_refused() {
        let dir = fixture();
        let server = start(&dir, "");
        for path in [
            "/../",
            "/guide/../../x",
            "/%2e%2e/secret",
            "/guide/%2E%2E/%2E%2E/x",
            "//etc/passwd",
            "/..%5Csecret",
            "/guide%5C..%5Cindex.html",
        ] {
            assert_eq!(request(&server, "GET", path).status, 404, "{path}");
        }
    }

    #[test]
    fn windows_streams_devices_and_aliases_are_refused_on_every_host() {
        let root = Path::new("site");
        for path in [
            "/index.html:$DATA",
            "/index.html%3A%24DATA",
            "/guide:stream/index.html",
            "/C:",
            "/nul",
            "/NUL.html",
            "/guide/con",
            "/Com1.css/x",
            "/lpt9.txt",
            "/aux%20.html",
            "/index.html.",
            "/index.html%20",
            "/guide./index.html",
            "/guide/./index.html",
        ] {
            assert_eq!(resolve(root, "/", path), None, "{path}");
        }
        for (path, file) in [
            ("/guide/", "guide/"),
            ("/guide/index.html", "guide/index.html"),
            ("/console.html", "console.html"),
            ("/.well-known/x", ".well-known/x"),
            ("/a..b", "a..b"),
        ] {
            assert_eq!(resolve(root, "/", path), Some(root.join(file)), "{path}");
        }
        let dir = fixture();
        let server = start(&dir, "");
        assert_eq!(request(&server, "GET", "/index.html").status, 200);
        assert_eq!(
            request(&server, "GET", "/index.html%3A%3A%24DATA").status,
            404
        );
        assert_eq!(request(&server, "GET", "/nul").status, 404);
    }

    #[test]
    fn only_get_and_head_are_allowed() {
        let dir = fixture();
        let server = start(&dir, "");
        let post = request(&server, "POST", "/");
        assert_eq!(post.status, 405);
        assert!(post.head.contains("Allow: GET, HEAD"), "{}", post.head);
    }

    #[test]
    fn head_has_headers_and_no_body() {
        let dir = fixture();
        let server = start(&dir, "");
        let head = request(&server, "HEAD", "/");
        assert_eq!(head.status, 200);
        assert!(head.head.contains("Content-Length: 13"), "{}", head.head);
        assert_eq!(head.body, "");
    }

    #[test]
    fn base_prefix_scopes_the_site() {
        let dir = fixture();
        let server = start(&dir, "/rules_dx/");
        assert_eq!(request(&server, "GET", "/rules_dx/").status, 200);
        assert_eq!(
            request(&server, "GET", "/rules_dx/guide/").body,
            "<h1>guide</h1>"
        );
        assert_eq!(request(&server, "GET", "/").status, 404);
        assert_eq!(request(&server, "GET", "/guide/").status, 404);
    }

    #[test]
    fn dropping_the_handle_stops_the_server() {
        let dir = fixture();
        let server = start(&dir, "");
        let addr = server.local_addr();
        drop(server);
        let _unused4 = TcpStream::connect(addr).unwrap_err();
    }

    #[test]
    fn serving_stops_once_asked() {
        let dir = fixture();
        let site = Site::bind("127.0.0.1", 0, dir.as_ref().to_path_buf(), "").expect("bind");
        let addr = site.local_addr().expect("addr");
        let stop = AtomicBool::new(false);
        let flag = &stop;
        thread::scope(|scope| {
            let server = scope.spawn(move || site.serve_until(&|| flag.load(Ordering::SeqCst)));
            let mut stream = TcpStream::connect(addr).expect("connect");
            write!(stream, "GET / HTTP/1.1\r\nHost: x\r\n\r\n").expect("send");
            let mut raw = String::new();
            let _unused3 = stream.read_to_string(&mut raw).expect("read");
            stop.store(true, Ordering::SeqCst);
            server.join().expect("server thread").expect("serve");
            assert!(raw.ends_with("<h1>home</h1>"), "{raw}");
        });
    }

    #[test]
    fn binding_a_taken_port_fails() {
        let dir = fixture();
        let server = start(&dir, "");
        let port = server.local_addr().port();
        let _unused = Site::bind("127.0.0.1", port, dir.as_ref().to_path_buf(), "").unwrap_err();
    }

    fn raw(handle: &Handle, bytes: &[u8]) -> String {
        let mut stream = TcpStream::connect(handle.local_addr()).expect("connect");
        stream
            .set_read_timeout(Some(dx_test_wait::time_left()))
            .expect("timeout");
        drop(stream.write_all(bytes));
        let mut out = Vec::new();
        drop(stream.read_to_end(&mut out));
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn oversized_request_line_gets_400() {
        let dir = fixture();
        let server = start(&dir, "");
        let long = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(1 << 20));
        assert!(raw(&server, long.as_bytes()).starts_with("HTTP/1.1 400 "));
    }

    #[test]
    fn endless_headers_get_400() {
        let dir = fixture();
        let server = start(&dir, "");
        let mut request = String::from("GET / HTTP/1.1\r\n");
        for i in 0i32..5_000i32 {
            write!(request, "X-{i}: y\r\n").unwrap();
        }
        request.push_str("\r\n");
        assert!(raw(&server, request.as_bytes()).starts_with("HTTP/1.1 400 "));
    }

    #[test]
    fn non_utf8_request_line_gets_400() {
        let dir = fixture();
        let server = start(&dir, "");
        let reply = raw(&server, b"GET /\xff\xfe HTTP/1.1\r\n\r\n");
        assert!(reply.starts_with("HTTP/1.1 400 "), "{reply}");
    }

    #[test]
    fn percent_escapes_need_two_hex_digits() {
        assert_eq!(percent_decode("%+1"), None);
        assert_eq!(percent_decode("%-1"), None);
        assert_eq!(percent_decode("%4"), None);
        assert_eq!(percent_decode("a%41"), Some("aA".to_owned()));
    }

    #[test]
    fn extensions_match_any_case() {
        assert_eq!(content_type(Path::new("A.CSS")), "text/css; charset=utf-8");
        assert_eq!(
            content_type(Path::new("Index.Html")),
            "text/html; charset=utf-8"
        );
    }
}
