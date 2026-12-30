use alloc::sync::Arc;
use std::collections::HashMap;
use std::io::Result as IoResult;
use std::io::{BufRead, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::thread;
use tokio::runtime;

pub type RequestLog = Arc<Mutex<Vec<String>>>;

#[derive(Debug)]
pub struct Reply {
    pub body: Vec<u8>,
    pub content_type: &'static str,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
    pub method: String,
    pub target: String,
}

impl Request {
    #[must_use]
    #[inline]
    pub fn header(&self, name: &str) -> Option<&str> {
        header_in(&self.headers, name)
    }

    fn of(request: &http::Request<h2::RecvStream>) -> Self {
        Self {
            body: Vec::new(),
            headers: request
                .headers()
                .iter()
                .map(|(name, value)| {
                    let value = String::from_utf8_lossy(value.as_bytes());
                    (name.as_str().to_owned(), value.into_owned())
                })
                .collect(),
            method: request.method().as_str().to_owned(),
            target: request.uri().path().to_owned(),
        }
    }

    fn read(reader: &mut impl BufRead) -> IoResult<Self> {
        let mut line = String::new();
        let _request_line = reader.read_line(&mut line)?;
        let mut words = line.split_whitespace().map(str::to_owned);
        let method = words.next().unwrap_or_default();
        let target = words.next().unwrap_or_default();
        let headers = read_headers(reader)?;
        let length = header_in(&headers, "Content-Length")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0usize);
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body)?;
        Ok(Self {
            body,
            headers,
            method,
            target,
        })
    }
}

fn header_in<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|pair| pair.0.eq_ignore_ascii_case(name))
        .map(|pair| pair.1.as_str())
}

fn read_headers(reader: &mut impl BufRead) -> IoResult<Vec<(String, String)>> {
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        let _header_bytes = reader.read_line(&mut line)?;
        let Some((name, value)) = line.trim().split_once(':') else {
            return Ok(headers);
        };
        headers.push((name.trim().to_owned(), value.trim().to_owned()));
    }
}

pub const GRPC_ACCEPTS: &str = "200 OK\r\nContent-Type: application/grpc";
pub const GRPC_REJECTS: &str = "200 OK\r\nContent-Type: application/grpc\r\ngrpc-status: 16";

#[inline]
pub fn grpc_cache<F>(head: F) -> IoResult<(u16, RequestLog)>
where
    F: Fn(&Request) -> &'static str + Send + Sync + 'static,
{
    let log: RequestLog = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&log);
    let port = accept(move |connection| {
        let Ok(runtime) = runtime::Builder::new_current_thread().enable_io().build() else {
            return;
        };
        runtime.block_on(serve_h2(connection, &head, &seen));
    })?;
    Ok((port, log))
}

async fn serve_h2(
    connection: TcpStream,
    head: &(dyn Fn(&Request) -> &'static str + Send + Sync),
    seen: &Mutex<Vec<String>>,
) {
    if connection.set_nonblocking(true).is_err() {
        return;
    }
    let Ok(stream) = tokio::net::TcpStream::from_std(connection) else {
        return;
    };
    let Ok(mut session) = h2::server::handshake(stream).await else {
        return;
    };
    while let Some(Ok((request, mut respond))) = session.accept().await {
        let request = Request::of(&request);
        let answer = response_head(head(&request));
        if let Ok(mut entries) = seen.lock() {
            entries.push(request.target);
        }
        drop(respond.send_response(answer, true));
    }
}

fn response_head(head: &str) -> http::Response<()> {
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().next())
        .expect("status line");
    let mut response = http::Response::builder().status(status);
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        response = response.header(name, value.trim());
    }
    response.body(()).expect("response head")
}

fn answer(connection: TcpStream, respond: &dyn Fn(Request) -> Option<Reply>) {
    let mut reader = BufReader::new(connection);
    let Ok(request) = Request::read(&mut reader) else {
        return;
    };
    let head_only = request.method == "HEAD";
    let (status, kind, body) = match respond(request) {
        Some(reply) => ("200 OK", reply.content_type, reply.body),
        None => ("404 Not Found", "text/plain", Vec::new()),
    };
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: {kind}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut stream = reader.into_inner();
    drop(stream.write_all(header.as_bytes()));
    if !head_only {
        drop(stream.write_all(&body));
    }
}

#[derive(Debug)]
pub struct Response {
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
    pub status: u16,
}

impl Response {
    #[must_use]
    #[inline]
    pub fn header(&self, name: &str) -> Option<&str> {
        header_in(&self.headers, name)
    }
}

#[inline]
#[must_use]
pub fn request(port: u16, method: &str, path: &str) -> Response {
    send(port, method, path, &[], &[])
}

#[inline]
#[must_use]
pub fn send(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Response {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(dx_test_wait::time_left()))
        .expect("read timeout");
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: local\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in headers {
        head.extend([name, ": ", value, "\r\n"]);
    }
    head.push_str("\r\n");
    stream
        .write_all(&[head.as_bytes(), body].concat())
        .expect("send request");
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    let _status_bytes = reader.read_line(&mut status_line).expect("status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .expect("numeric status");
    let response_headers = read_headers(&mut reader).expect("response headers");
    let mut content = Vec::new();
    let _body_bytes = reader.read_to_end(&mut content).expect("response body");
    Response {
        body: content,
        headers: response_headers,
        status,
    }
}

#[inline]
pub fn requests(log: &RequestLog) -> Vec<String> {
    log.lock()
        .map(|entries| entries.clone())
        .unwrap_or_default()
}

#[inline]
pub fn serve<F>(respond: F) -> IoResult<(String, RequestLog)>
where
    F: Fn(&str) -> Option<Reply> + Send + Sync + 'static,
{
    let log: RequestLog = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&log);
    let url = listen(move |request| {
        if let Ok(mut entries) = seen.lock() {
            entries.push(request.target.clone());
        }
        respond(&request.target)
    })?;
    Ok((url, log))
}

#[inline]
#[must_use]
pub fn release_base() -> &'static str {
    &RELEASE_BASE
}

#[inline]
#[must_use]
pub fn unpublished_release_base() -> String {
    format!("{}/unpublished", release_base())
}

static RELEASE_BASE: LazyLock<String> =
    LazyLock::new(|| serve(release_source).expect("serve the fake release").0);

fn release_source(target: &str) -> Option<Reply> {
    let version = target.strip_suffix("/source.json")?.strip_prefix("/v")?;
    let body = format!(
        "{{\"integrity\": \"sha256-test\", \"strip_prefix\": \"rules_dx-{version}\", \"url\": \"{}/v{version}/rules_dx-{version}.tar.gz\"}}",
        release_base()
    );
    Some(Reply {
        body: body.into_bytes(),
        content_type: "application/json",
    })
}

fn listen<F>(respond: F) -> IoResult<String>
where
    F: Fn(Request) -> Option<Reply> + Send + Sync + 'static,
{
    let port = accept(move |stream| answer(stream, &respond))?;
    Ok(format!("http://127.0.0.1:{port}"))
}

fn accept<F>(serve_one: F) -> IoResult<u16>
where
    F: Fn(TcpStream) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let serve_all = Arc::new(serve_one);
    let _unused = thread::spawn(move || {
        for accepted in listener.incoming() {
            let Ok(stream) = accepted else { continue };
            let serve_here = Arc::clone(&serve_all);
            let _unused = thread::spawn(move || serve_here(stream));
        }
    });
    Ok(port)
}

#[derive(Debug)]
pub struct FakeCache {
    seen: Arc<Mutex<Vec<Request>>>,
    url: String,
}

impl FakeCache {
    #[inline]
    pub fn start() -> IoResult<Self> {
        let seen: Arc<Mutex<Vec<Request>>> = Arc::default();
        let log = Arc::clone(&seen);
        let blobs = Mutex::new(HashMap::new());
        let url = listen(move |request| {
            log.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(request.clone());
            let mut stored = blobs.lock().unwrap_or_else(PoisonError::into_inner);
            let body = if request.method == "PUT" {
                drop(stored.insert(request.target, request.body));
                Vec::new()
            } else {
                stored.get(&request.target).cloned()?
            };
            drop(stored);
            Some(Reply {
                body,
                content_type: "application/octet-stream",
            })
        })?;
        Ok(Self { seen, url })
    }

    #[must_use]
    #[inline]
    pub fn take_requests(&self) -> Vec<Request> {
        core::mem::take(&mut *self.seen.lock().unwrap_or_else(PoisonError::into_inner))
    }

    #[must_use]
    #[inline]
    pub fn url(&self) -> &str {
        &self.url
    }
}
