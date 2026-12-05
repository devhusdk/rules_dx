//! Runs the independent shared-tasks consumer in a real Firefox.

#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::io::{BufRead as _, BufReader};
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::channel;

    use dx_site_browser::{Browser, wait_for};
    use std::env;
    use std::thread;

    const CONSUMER_SERVE: &str = "DX_SHARED_CONSUMER_SERVE";
    const FIREFOX: &str = "DX_FIREFOX";

    struct Server {
        child: Child,
        port: u16,
    }

    impl Server {
        fn start() -> Self {
            let rel = env::var(CONSUMER_SERVE).expect("consumer serve env is set");
            let path = dx_testing::resolve_runfiles(&rel);
            let mut child = Command::new(&path)
                .arg("--port=0")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn the consumer server");
            let stdout = child.stdout.take().expect("piped stdout");
            let (done, ready) = channel();
            drop(thread::spawn(move || {
                let mut line = String::new();
                let outcome = BufReader::new(stdout).read_line(&mut line);
                done.send((outcome, line)).unwrap_or_default();
            }));
            let (outcome, line) = ready
                .recv_timeout(Duration::from_secs(30))
                .expect("consumer server ready");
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

    #[test]
    fn independent_consumer_renders_its_own_board_in_a_browser() {
        let server = Server::start();
        let scratch = dx_test_scratch::scratch("consumer-profile").unwrap();
        let profile = scratch.path();
        let mut browser =
            Browser::start(&firefox_binary(), profile).expect("start Firefox for the consumer");
        browser
            .navigate(&server.url("/"))
            .expect("load the consumer");
        assert!(
            wait_for(
                &mut browser,
                "return document.getElementById('c-version').textContent !== 'loading'",
                30,
            )
            .expect("poll the consumer board"),
            "the consumer application never ran",
        );
        assert_eq!(
            browser
                .count("return document.querySelectorAll('#c-tasks li').length")
                .expect("count the consumer tasks"),
            2,
        );
        assert_eq!(
            text(&mut browser, "c-summary"),
            "tasks=2 done=1 open=1 assets=1"
        );
        assert_eq!(
            text(&mut browser, "c-asset"),
            "asset notes.txt bytes=22 adler32:62990818",
            "the consumer keeps its own asset",
        );
        assert_eq!(text(&mut browser, "c-version"), "2.0.0");
        let _clicked = browser
            .script("document.getElementById('c-add').click(); return true;")
            .expect("click the consumer control");
        assert!(
            wait_for(
                &mut browser,
                "return document.getElementById('c-reply').textContent === 'ok:added 3'",
                30,
            )
            .expect("poll the consumer reply"),
            "the consumer control never applied its command",
        );
        assert_eq!(
            text(&mut browser, "c-summary"),
            "tasks=3 done=1 open=2 assets=1"
        );
    }
}
