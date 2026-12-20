#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::env;
    use std::fs;
    use std::io::{BufRead as _, BufReader};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::channel;
    use std::thread;

    const APP: &str = "javascript/tests/fixtures/web_app/app";
    const PACKAGE: &str = "javascript/tests/fixtures/web_app/bundle";
    const SERVE: &str = "DX_WEB_SERVE";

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

    fn staged(name: &str) -> PathBuf {
        let path = dx_testing::resolve_runfiles(&format!("{PACKAGE}/{name}"));
        assert!(path.exists(), "missing bundle file: {name}");
        path
    }

    fn app(name: &str) -> PathBuf {
        dx_testing::resolve_runfiles(&format!("{APP}/{name}"))
    }

    #[test]
    fn bundle_is_the_app_entry_under_the_bundler_banner() {
        let app_entry = fs::read_to_string(app("wasm_hello_web.js")).expect("readable entry");
        assert_eq!(
            fs::read_to_string(staged("wasm_hello_web.js")).expect("readable bundle"),
            format!("/* stub bundle defines=MODE=release minify=true */\n{app_entry}"),
        );
    }

    #[test]
    fn bundle_records_settings_in_meta() {
        let meta: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(staged("meta.json")).expect("readable meta"))
                .expect("meta.json is JSON");
        assert_eq!(
            meta,
            serde_json::json!({
                "config": "{\"mode\": \"release\"}\n",
                "defines": ["MODE=release"],
                "minify": true,
            })
        );
    }

    #[test]
    fn bundle_carries_the_app_loader_and_wasm_unchanged() {
        for name in ["index.html", "wasm_hello_web_bg.wasm"] {
            assert!(
                fs::read(staged(name)).expect("readable bundle file")
                    == fs::read(app(name)).expect("readable app file"),
                "{name} changed in the bundle"
            );
        }
    }

    #[test]
    fn bundle_serves_over_http() {
        let root = staged("wasm_hello_web.js")
            .parent()
            .expect("parent")
            .to_path_buf();
        let rel = env::var(SERVE).expect("serve env is set");
        let path = dx_testing::resolve_runfiles(&rel);
        let root_arg = format!("--root={}", root.to_string_lossy());
        let mut child = Command::new(&path)
            .args(["--port=0", &root_arg])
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
                "bad ready line {line:?}: {}",
                String::from_utf8_lossy(&output.stderr),
            );
        }
        let port = ready_port(&line);
        let response = dx_testing::http::request(port, "GET", "/wasm_hello_web.js");
        assert_eq!(
            (
                response.status,
                response.header("content-type"),
                response.body == fs::read(staged("wasm_hello_web.js")).expect("readable bundle"),
            ),
            (200, Some("text/javascript; charset=utf-8"), true),
        );
        child.kill().expect("stop the server");
        let _status = child.wait().expect("reap the server");
    }
}
