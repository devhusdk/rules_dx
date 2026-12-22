#[cfg(test)]
mod tests {
    use std::env;
    use std::net::TcpStream;
    use std::path::{Path, PathBuf};

    use dx_site_browser::{Browser, wait_for};
    use dx_testing::WebServer;

    const APP: &str = "examples/shared-rust/app_release/app";
    const FIREFOX: &str = "DX_FIREFOX";
    const SERVE: &str = "DX_SHARED_SERVE";

    fn serve(root: &Path) -> WebServer {
        let rel = env::var(SERVE).expect("serve env is set");
        let arg = format!("--root={}", root.to_string_lossy());
        WebServer::start(&dx_testing::resolve_runfiles(&rel), &[&arg])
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
        drop(
            browser
                .script(&format!(
                    "document.getElementById('command').value = {command:?}; \
                 document.getElementById('run').click(); \
                 return true;"
                ))
                .expect("drive the command control"),
        );
        let wait = format!("return document.getElementById('reply').textContent === {reply:?}");
        assert!(
            wait_for(browser, &wait).expect("poll the reply"),
            "{command:?} never replied {reply:?}, got {:?}",
            text(browser, "reply"),
        );
    }

    #[test]
    fn relocated_release_app_renders_and_drives_the_shared_board() {
        let index = dx_testing::resolve_runfiles(&format!("{APP}/index.html"));
        let root = index.parent().expect("app dir").to_path_buf();
        let scratch = dx_test_scratch::tempdir("shared-relocated");
        let relocated = scratch.path();
        dx_testing::copy_tree(&root, relocated);
        let server = serve(relocated);
        let profile_scratch = dx_test_scratch::tempdir("firefox-profile");
        let profile = profile_scratch.path();
        let mut browser = Browser::start(&firefox_binary(), profile, dx_test_wait::time_left())
            .expect("start Firefox for the shared app");
        browser.navigate(&server.url("/")).expect("load the app");
        assert!(
            wait_for(
                &mut browser,
                "return document.getElementById('version').textContent !== 'loading'",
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
