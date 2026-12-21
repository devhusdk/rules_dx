#[cfg(test)]
mod tests {
    use core::time::Duration;
    use dx_test_scratch::KillOnDrop;
    use dx_testing::CommandExt as _;
    use dx_testing::http::request;
    use std::env;
    use std::fs;
    use std::io::{BufRead as _, BufReader};
    use std::net::TcpListener;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::channel;
    use std::thread;

    const APP: &str = "javascript/tests/fixtures/web_app/app";
    const SERVE: &str = "DX_WEB_SERVE";
    const SERVE_ISOLATED: &str = "DX_WEB_SERVE_ISOLATED";
    const CONSUMER_SERVE: &str = "DX_WEB_CONSUMER_SERVE";

    struct Server {
        child: KillOnDrop,
        port: u16,
    }

    impl Server {
        fn start(env: &str, extra: &[&str]) -> Self {
            let rel = env::var(env).expect("serve env is set");
            let path = dx_testing::resolve_runfiles(&rel);
            let mut child = Command::new(&path)
                .arg("--port=0")
                .args(extra)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn the server");
            let stdout = child.stdout.take().expect("piped stdout");
            let (done, ready) = channel();
            drop(thread::spawn(move || {
                let mut line = String::new();
                let outcome = BufReader::new(stdout).read_line(&mut line);
                drop(done.send((outcome, line)));
            }));
            let (outcome, line) = ready
                .recv_timeout(Duration::from_secs(30))
                .expect("server ready");
            let _bytes = outcome.expect("read the ready line");
            if !line.starts_with("dx-web-serve ready ") {
                child.kill().expect("stop the failed server");
                let output = child.wait_with_output().expect("reap the failed server");
                panic!(
                    "bad ready line {line:?} from {path:?}: {}",
                    String::from_utf8_lossy(&output.stderr),
                );
            }
            let port = ready_port(&line);
            Self {
                child: KillOnDrop::new(child),
                port,
            }
        }

        fn stop(self) {
            let mut server = self;
            server.child.stop().expect("stop the server");
        }
    }

    fn app_file(name: &str) -> Vec<u8> {
        fs::read(dx_testing::resolve_runfiles(&format!("{APP}/{name}"))).expect("readable app file")
    }

    fn error(message: &str) -> Vec<String> {
        vec![format!("dx-web-serve: error: {message}")]
    }

    fn ready_port(line: &str) -> u16 {
        let url = line.split("url=").nth(1).expect("ready url");
        url.split(':')
            .nth(2)
            .expect("url port")
            .split('/')
            .next()
            .expect("port value")
            .parse()
            .expect("numeric port")
    }

    fn run_once(env: &str, extra: &[&str]) -> (Option<i32>, Vec<String>) {
        let rel = env::var(env).expect("serve env is set");
        let path = dx_testing::resolve_runfiles(&rel);
        let output = Command::new(&path)
            .args(extra)
            .run_output()
            .expect("run the server");
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
                .lines()
                .map(str::to_owned)
                .collect(),
        )
    }

    #[test]
    fn serves_index_with_html_type() {
        let server = Server::start(SERVE, &[]);
        let response = request(server.port, "GET", "/");
        assert_eq!(response.status, 200, "index status");
        assert_eq!(
            response.header("content-type"),
            Some("text/html; charset=utf-8"),
            "index media type",
        );
        assert_eq!(response.header("x-app"), Some("web"), "custom header");
        assert!(response.body == app_file("index.html"), "index body");
    }

    #[test]
    fn serves_entry_with_javascript_type() {
        let server = Server::start(SERVE, &[]);
        let response = request(server.port, "GET", "/wasm_hello_web.js");
        assert_eq!(response.status, 200, "entry status");
        assert_eq!(
            response.header("content-type"),
            Some("text/javascript; charset=utf-8"),
            "entry media type",
        );
        assert!(response.body == app_file("wasm_hello_web.js"), "entry body");
    }

    #[test]
    fn serves_wasm_with_wasm_type() {
        let server = Server::start(SERVE, &[]);
        let response = request(server.port, "GET", "/wasm_hello_web_bg.wasm");
        assert_eq!(response.status, 200, "wasm status");
        assert_eq!(
            response.header("content-type"),
            Some("application/wasm"),
            "wasm media type"
        );
        assert!(
            response.body == app_file("wasm_hello_web_bg.wasm"),
            "wasm body"
        );
    }

    #[test]
    fn serves_declared_asset() {
        let server = Server::start(SERVE, &[]);
        let response = request(server.port, "GET", "/assets/data.txt");
        assert_eq!(response.status, 200, "asset status");
        assert_eq!(
            response.header("content-type"),
            Some("text/plain; charset=utf-8"),
            "asset media type",
        );
        assert_eq!(response.body, b"dx web asset\n", "asset body");
    }

    #[test]
    fn missing_asset_is_404() {
        let server = Server::start(SERVE, &[]);
        let response = request(server.port, "GET", "/missing.js");
        assert_eq!(response.status, 404, "missing status");
        assert_eq!(
            response.header("x-app"),
            Some("web"),
            "headers ride on errors too"
        );
    }

    #[test]
    fn traversal_is_404() {
        let server = Server::start(SERVE, &[]);
        for path in ["/../secret", "/%2e%2e/secret", "/assets/../../secret"] {
            let response = request(server.port, "GET", path);
            assert_eq!(response.status, 404, "traversal {path} must not escape");
        }
    }

    #[test]
    fn head_has_no_body() {
        let server = Server::start(SERVE, &[]);
        let response = request(server.port, "HEAD", "/");
        assert_eq!(response.status, 200, "head status");
        assert_eq!(
            response.header("content-type"),
            Some("text/html; charset=utf-8"),
            "head media type",
        );
        assert!(response.body.is_empty(), "head must not carry a body");
    }

    #[test]
    fn rejects_write_methods() {
        let server = Server::start(SERVE, &[]);
        let response = request(server.port, "POST", "/");
        assert_eq!(response.status, 405, "post status");
        assert_eq!(
            response.header("allow"),
            Some("GET, HEAD"),
            "allow names reads"
        );
    }

    #[test]
    fn isolated_server_sends_isolation_headers() {
        let server = Server::start(SERVE_ISOLATED, &[]);
        let response = request(server.port, "GET", "/");
        assert_eq!(response.status, 200, "isolated status");
        assert_eq!(
            response.header("cross-origin-opener-policy"),
            Some("same-origin"),
            "opener policy",
        );
        assert_eq!(
            response.header("cross-origin-embedder-policy"),
            Some("require-corp"),
            "embedder policy",
        );
    }

    #[test]
    fn plain_server_omits_isolation_headers() {
        let server = Server::start(SERVE, &[]);
        let response = request(server.port, "GET", "/");
        assert_eq!(
            response.header("cross-origin-opener-policy"),
            None,
            "no opener policy"
        );
        assert_eq!(
            response.header("cross-origin-embedder-policy"),
            None,
            "no embedder policy"
        );
    }

    #[test]
    fn colliding_port_fails() {
        let held = TcpListener::bind(("127.0.0.1", 0)).expect("hold a port");
        let port = held.local_addr().expect("held port").port();
        let (code, stderr) = run_once(SERVE, &[&format!("--port={port}")]);
        let bind_failure = format!("dx-web-serve: error: cannot bind 127.0.0.1: {port}: ");
        let failures = stderr
            .iter()
            .filter_map(|line| line.strip_prefix(&bind_failure))
            .count();
        assert_eq!(
            (code, failures, stderr.len()),
            (Some(1i32), 1, 1),
            "{stderr:?}"
        );
    }

    #[test]
    fn non_loopback_host_is_refused() {
        let (code, stderr) = run_once(SERVE, &["--host=0.0.0.0"]);
        assert_eq!(
            (code, stderr),
            (Some(2i32), error("refuses non-loopback host 0.0.0.0"))
        );
    }

    #[test]
    fn bad_port_fails() {
        let (code, stderr) = run_once(SERVE, &["--port=99999"]);
        assert_eq!((code, stderr), (Some(2i32), error("bad port 99999")));
    }

    #[test]
    fn missing_root_fails() {
        let (code, stderr) = run_once(SERVE, &["--root=/nonexistent-dx-web-root"]);
        assert_eq!(
            (code, stderr),
            (Some(2i32), error("no directory /nonexistent-dx-web-root"))
        );
    }

    #[test]
    fn missing_index_fails() {
        let empty = dx_test_scratch::tempdir("web-empty");
        let root = empty.path().to_string_lossy().into_owned();
        let (code, stderr) = run_once(SERVE, &[&format!("--root={root}")]);
        assert_eq!(
            (code, stderr),
            (Some(2i32), error(&format!("no index.html in {root}")))
        );
    }

    #[test]
    fn missing_wasm_fails() {
        let scratch = dx_test_scratch::tempdir("web-broken");
        let broken = scratch.path();
        fs::write(broken.join("index.html"), "<html></html>").expect("write index");
        fs::write(
            broken.join("manifest.json"),
            "{\"entry\": \"nope.js\", \"wasm\": \"nope.wasm\", \"version\": 1}",
        )
        .expect("write manifest");
        let root = broken.to_string_lossy().into_owned();
        let (code, stderr) = run_once(SERVE, &[&format!("--root={root}")]);
        assert_eq!((code, stderr), (Some(2i32), error("missing nope.js")));
    }

    #[test]
    fn foreign_manifest_is_not_checked() {
        for (name, text) in [
            ("pwa", "{\"name\": \"app\", \"start_url\": \"/\"}"),
            ("list", "[]"),
        ] {
            let scratch = dx_test_scratch::tempdir(&format!("web-{name}"));
            let app = scratch.path();
            fs::write(app.join("index.html"), "<html></html>").expect("write index");
            fs::write(app.join("manifest.json"), text).expect("write manifest");
            let root = app.to_string_lossy().into_owned();
            let server = Server::start(SERVE, &[&format!("--root={root}")]);
            let response = request(server.port, "GET", "/");
            assert_eq!(
                response.status, 200,
                "{name} manifest must not block serving"
            );
            server.stop();
        }
    }

    #[test]
    fn launcher_stays_attached() {
        let mut server = Server::start(SERVE, &[]);
        let before = server.child.try_wait().expect("poll the launcher");
        assert!(before.is_none(), "launcher detached");
        let response = request(server.port, "GET", "/");
        assert_eq!(response.status, 200);
        let after = server.child.try_wait().expect("poll the launcher");
        assert!(after.is_none(), "launcher detached");
        server.stop();
    }

    #[test]
    fn consumer_overrides_flow_through() {
        let server = Server::start(CONSUMER_SERVE, &[]);
        let response = request(server.port, "GET", "/");
        assert_eq!(response.status, 200, "consumer index status");
        assert_eq!(
            response.header("x-consumer"),
            Some("web-consumer"),
            "consumer header override",
        );
        assert_eq!(
            response.header("x-app"),
            None,
            "consumer keeps its own headers"
        );
        assert!(
            response.body
                == fs::read(
                    dx_testing::rlocation("web_consumer/consumer_app/index.html")
                        .expect("consumer index in the runfiles")
                )
                .expect("readable consumer index"),
            "consumer body"
        );
    }
}
