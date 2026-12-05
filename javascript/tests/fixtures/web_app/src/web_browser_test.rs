//! Loads the relocated application in a real Firefox and runs it.

#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::io::{BufRead as _, BufReader};
    use std::net::TcpStream;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::channel;

    use dx_site_browser::{Browser, wait_for};
    use std::env;
    use std::fs;
    use std::thread;

    const APP: &str = "javascript/tests/fixtures/web_app/app";
    const FIREFOX: &str = "DX_FIREFOX";
    const SERVE: &str = "DX_WEB_SERVE";

    struct Server {
        child: Child,
        port: u16,
    }

    impl Server {
        fn start(root: &Path) -> Self {
            let rel = env::var(SERVE).expect("serve env is set");
            let path = dx_testing::resolve_runfiles(&rel);
            let arg = format!("--root={}", root.to_string_lossy());
            let mut child = Command::new(&path)
                .args(["--port=0", &arg])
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
            let port = ready_port(&line);
            Self { child, port }
        }

        fn url(&self, path: &str) -> String {
            format!("http://127.0.0.1:{}{path}", self.port)
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            drop(self.child.kill());
            drop(self.child.wait());
        }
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

    fn copy_tree(source: &Path, dest: &Path) {
        fs::create_dir_all(dest).expect("create dest");
        let mut entries: Vec<_> = fs::read_dir(source)
            .expect("read source")
            .map(|entry| entry.expect("dir entry"))
            .collect();
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let target = dest.join(entry.file_name());
            if fs::metadata(entry.path()).expect("file metadata").is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                let bytes = fs::read(entry.path()).expect("read file");
                fs::write(target, bytes).expect("write file");
            }
        }
    }

    fn firefox_binary() -> PathBuf {
        let path = dx_testing::env_file(FIREFOX);
        assert!(path.is_file(), "not a file: {}", path.display());
        path
    }

    fn missing_status(browser: &mut Browser) -> String {
        browser
            .script(
                "return fetch('./missing-asset.txt')\
                 .then(function (response) { return response.status; })\
                 .catch(function () { return -1; })",
            )
            .expect("fetch a missing asset")
            .to_string()
    }

    #[test]
    fn relocated_app_runs_wasm_in_a_browser() {
        let index = dx_testing::resolve_runfiles(&format!("{APP}/index.html"));
        let root = index.parent().expect("app dir").to_path_buf();
        let scratch = dx_test_scratch::scratch("web-relocated").unwrap();
        let relocated = scratch.path();
        copy_tree(&root, relocated);
        let server = Server::start(relocated);
        let profile_scratch = dx_test_scratch::scratch("firefox-profile").unwrap();
        let profile = profile_scratch.path();
        let mut browser =
            Browser::start(&firefox_binary(), profile).expect("start Firefox for the web app");
        browser.navigate(&server.url("/")).expect("load the app");
        assert!(
            wait_for(
                &mut browser,
                "return document.getElementById('proof').textContent !== 'loading' && document.getElementById('asset').textContent !== 'loading'",
                30,
            )
            .expect("poll the wasm proof"),
            "the wasm application or asset fetch never finished",
        );
        assert_eq!(
            browser
                .text("return document.getElementById('proof').textContent")
                .expect("the wasm proof"),
            "Hello from wasm, dx!",
            "unexpected wasm output",
        );
        assert_eq!(
            browser
                .text("return document.getElementById('asset').textContent")
                .expect("the staged asset"),
            "dx web asset",
            "unexpected asset output",
        );
        assert_eq!(
            missing_status(&mut browser),
            "404",
            "missing assets stay visible"
        );
        drop(TcpStream::connect(("127.0.0.1", server.port)).expect("server stays up"));
    }
}
