//! Runs the relocated Flutter web bundle in Firefox with the network denied.

#[cfg(test)]
mod tests {
<<<<<<< HEAD
    use std::env;
    use std::fs;
    use std::io::{Read as _, Write as _};
    use std::net::{TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::thread;

    use dx_site_browser::{Browser, wait_for};

=======

    use std::env;
    use std::fs;
    use std::io::{Read as _, Write as _};
    use std::net::{TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::thread;

    use dx_site_browser::{Browser, wait_for};

>>>>>>> origin/main
    fn copy_tree(source: &Path, dest: &Path) {
        fs::create_dir_all(dest).expect("create dest");
        for item in fs::read_dir(source).expect("read source") {
            let entry = item.expect("dir entry");
            let target = dest.join(entry.file_name());
            if fs::metadata(entry.path()).expect("metadata").is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
<<<<<<< HEAD
                let _copied = fs::copy(entry.path(), target).expect("copy file");
=======
                let _bytes = fs::copy(entry.path(), target).expect("copy file");
>>>>>>> origin/main
            }
        }
    }

    fn content_type(path: &Path) -> &'static str {
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("html") => "text/html",
            Some("js" | "mjs") => "text/javascript",
            Some("json") => "application/json",
            Some("wasm") => "application/wasm",
            Some("png") => "image/png",
            _ => "application/octet-stream",
        }
    }

    fn respond(mut stream: TcpStream, root: &Path) {
        let mut buffer = [0u8; 4096];
        let read = stream.read(&mut buffer).expect("read request");
<<<<<<< HEAD
        let request = String::from_utf8_lossy(buffer.get(..read).expect("read within buffer"));
=======
        let request = String::from_utf8_lossy(&buffer[..read]);
>>>>>>> origin/main
        let target = request
            .split_whitespace()
            .nth(1)
            .unwrap_or("/")
            .split('?')
            .next()
            .unwrap_or("/");
        let trimmed = target.trim_start_matches('/');
        let relative = if trimmed.is_empty() {
            "index.html"
        } else {
            trimmed
        };
        let path = root.join(relative);
        let (status, body) = match fs::read(&path) {
            Ok(body) if !relative.contains("..") => ("200 OK", body),
            _ => ("404 Not Found", Vec::new()),
        };
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            content_type(&path),
            body.len(),
        );
        drop(stream.write_all(head.as_bytes()));
        drop(stream.write_all(&body));
<<<<<<< HEAD
    }

    fn serve(root: PathBuf) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local address").port();
        drop(thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let stream_root = root.clone();
                drop(thread::spawn(move || respond(stream, &stream_root)));
            }
        }));
        port
    }

    fn semantics_present(label: &str) -> String {
        format!(
            "return Array.from(document.querySelectorAll('flt-semantics')).some(function (node) {{ \
             return node.textContent === '{label}'; }})"
        )
    }

    #[test]
    fn relocated_bundle_counts_offline() {
        let scratch = dx_test_scratch::scratch("flutter-web").unwrap();
        let relocated = scratch.path();
        let bundles = env::var("DX_BUNDLE").expect("DX_BUNDLE must be set");
        let bundle = bundles
            .split(' ')
            .find(|path| path.ends_with("_web"))
            .expect("the bundle directory");
        copy_tree(&dx_testing::resolve_runfiles(bundle), relocated);
        let port = serve(relocated.to_path_buf());
        let profile_scratch = dx_test_scratch::scratch("firefox-profile").unwrap();
        let profile = profile_scratch.path();
        let mut browser =
            Browser::start(&dx_testing::env_file("DX_FIREFOX"), profile).expect("start Firefox");
        browser
            .navigate(&format!("http://127.0.0.1:{port}/"))
            .expect("load the app");
        assert!(
            wait_for(&mut browser, &semantics_present("No items"), 30).expect("poll the app"),
            "the app never showed its initial count",
        );
        drop(
            browser
            .script(
                "Array.from(document.querySelectorAll('flt-semantics')).find(function (node) { \
                 return node.getAttribute('role') === 'button' && node.textContent === 'Add item'; }).click()",
            )
            .expect("click the add button"),
        );
        assert!(
            wait_for(&mut browser, &semantics_present("One item"), 20).expect("poll the count"),
            "the count did not change after the click",
        );
        let outside = browser
            .text(
                "return performance.getEntriesByType('resource').map(function (entry) { \
                 return entry.name; }).filter(function (name) { \
                 return new URL(name).origin !== location.origin; }).join(',')",
            )
            .expect("list requests");
        assert_eq!(outside, "", "requests left loopback");
    }
=======
    }

    fn serve(root: PathBuf) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local address").port();
        drop(thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = root.clone();
                drop(thread::spawn(move || respond(stream, &shared)));
            }
        }));
        port
    }

    fn semantics_present(label: &str) -> String {
        format!(
            "return Array.from(document.querySelectorAll('flt-semantics')).some(function (node) {{ \
         return node.textContent === '{label}'; }})"
        )
    }

    #[test]
    fn relocated_bundle_counts_offline() {
        let scratch = dx_test_scratch::scratch("flutter-web").unwrap();
        let relocated = scratch.path();
        let bundles = env::var("DX_BUNDLE").expect("DX_BUNDLE must be set");
        let bundle = bundles
            .split(' ')
            .find(|path| path.ends_with("_web"))
            .expect("the bundle directory");
        copy_tree(&dx_testing::resolve_runfiles(bundle), relocated);
        let port = serve(relocated.to_path_buf());
        let profile_scratch = dx_test_scratch::scratch("firefox-profile").unwrap();
        let profile = profile_scratch.path();
        let mut browser =
            Browser::start(&dx_testing::env_file("DX_FIREFOX"), profile).expect("start Firefox");
        browser
            .navigate(&format!("http://127.0.0.1:{port}/"))
            .expect("load the app");
        assert!(
            wait_for(&mut browser, &semantics_present("No items"), 30).expect("poll the app"),
            "the app never showed its initial count",
        );
        let _clicked = browser
        .script(
            "Array.from(document.querySelectorAll('flt-semantics')).find(function (node) { \
             return node.getAttribute('role') === 'button' && node.textContent === 'Add item'; }).click()",
        )
        .expect("click the add button");
        assert!(
            wait_for(&mut browser, &semantics_present("One item"), 20).expect("poll the count"),
            "the count did not change after the click",
        );
        let outside = browser
            .text(
                "return performance.getEntriesByType('resource').map(function (entry) { \
             return entry.name; }).filter(function (name) { \
             return new URL(name).origin !== location.origin; }).join(',')",
            )
            .expect("list requests");
        assert_eq!(outside, "", "requests left loopback");
    }
>>>>>>> origin/main
}
