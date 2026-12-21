#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use dx_site_browser::{Browser, wait_for};
    use dx_testing::WebServer;
    use std::env;

    const CONSUMER_SERVE: &str = "DX_SHARED_CONSUMER_SERVE";
    const FIREFOX: &str = "DX_FIREFOX";

    fn serve() -> WebServer {
        let rel = env::var(CONSUMER_SERVE).expect("consumer serve env is set");
        WebServer::start(&dx_testing::resolve_runfiles(&rel), &[])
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
        let server = serve();
        let scratch = dx_test_scratch::tempdir("consumer-profile");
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
