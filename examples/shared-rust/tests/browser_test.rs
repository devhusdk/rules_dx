//! Relocated release app renders and drives the shared board in Firefox.

#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::env;
    use std::fs;
    use std::io::{BufRead as _, BufReader};
    use std::net::TcpStream;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc;
    use std::thread;

    use dx_site_browser::{Browser, wait_for};

    const APP: &str = "examples/shared-rust/app_release/app";
    const FIREFOX: &str = "DX_FIREFOX";
    const SERVE: &str = "DX_SHARED_SERVE";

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
            let (done, ready) = mpsc::channel();
            drop(thread::spawn(move || {
                let mut line = String::new();
                let outcome = BufReader::new(stdout).read_line(&mut line);
                drop(done.send((outcome, line)));
            }));
            let (outcome, line) = ready
                .recv_timeout(Duration::from_secs(30))
                .expect("server ready");
            drop(outcome.expect("read the ready line"));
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
        entries.sort_by_key(|entry| entry.file_name());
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

    fn text(browser: &mut Browser, id: &str) -> String {
        browser
            .text(&format!(
                "return document.getElementById('{id}').textContent"
            ))
            .unwrap_or_else(|error| panic!("read #{id}: {error}"))
    }

    fn lines(browser: &mut Browser) -> Vec<String> {
        let joined = browser
            .text(
                "return Array.from(document.querySelectorAll('#tasks li')) \
                 .map((item) => item.textContent).join('\\n')",
            )
            .expect("read the rendered tasks");
        joined.lines().map(str::to_owned).collect()
    }

    fn apply(browser: &mut Browser, command: &str, reply: &str) {
        browser
            .script(&format!(
                "document.getElementById('command').value = {command:?}; \
                 document.getElementById('run').click(); \
                 return true;"
            ))
            .expect("drive the command control");
        let wait = format!("return document.getElementById('reply').textContent === {reply:?}");
        assert!(
            wait_for(browser, &wait, 30).expect("poll the reply"),
            "{command:?} never replied {reply:?}, got {:?}",
            text(browser, "reply"),
        );
    }

    #[test]
    fn relocated_release_app_renders_and_drives_the_shared_board() {
        let index = dx_testing::resolve_runfiles(&format!("{APP}/index.html"));
        let root = index.parent().expect("app dir").to_path_buf();
        let scratch = dx_test_scratch::scratch("shared-relocated").expect("scratch directory");
        let relocated = scratch.path();
        copy_tree(&root, relocated);
        let server = Server::start(relocated);
        let profile_scratch =
            dx_test_scratch::scratch("firefox-profile").expect("scratch directory");
        let profile = profile_scratch.path();
        let mut browser =
            Browser::start(&firefox_binary(), profile).expect("start Firefox for the shared app");
        browser.navigate(&server.url("/")).expect("load the app");
        assert!(
            wait_for(
                &mut browser,
                "return document.getElementById('version').textContent !== 'loading'",
                30,
            )
            .expect("poll the shared board"),
            "the shared application never ran",
        );
        assert_eq!(
            lines(&mut browser),
            [
                "[x] 1 Pin the Rust toolchain",
                "[ ] 2 Draft release notes @notes.txt",
                "[ ] 3 Record emulator evidence",
                "[ ] 4 Ship the browser build",
            ],
        );
        assert_eq!(
            text(&mut browser, "summary"),
            "tasks=4 done=1 open=3 assets=1"
        );
        assert_eq!(
            text(&mut browser, "asset"),
            "asset notes.txt bytes=41 adler32:3d6a0e9d"
        );
        assert_eq!(text(&mut browser, "load-error"), "err:missing_marker");
        assert_eq!(text(&mut browser, "version"), "2.0.0");
        assert_eq!(text(&mut browser, "build"), "release");
        apply(&mut browser, "add Ship the browser release", "ok:added 5");
        apply(&mut browser, "done 2", "ok:done 2");
        apply(&mut browser, "done 9", "err:no_such_task");
        assert_eq!(
            lines(&mut browser),
            [
                "[x] 1 Pin the Rust toolchain",
                "[x] 2 Draft release notes @notes.txt",
                "[ ] 3 Record emulator evidence",
                "[ ] 4 Ship the browser build",
                "[ ] 5 Ship the browser release",
            ],
        );
        assert_eq!(
            text(&mut browser, "summary"),
            "tasks=5 done=2 open=3 assets=1"
        );
        drop(TcpStream::connect(("127.0.0.1", server.port)).expect("server stays up"));
    }
}
