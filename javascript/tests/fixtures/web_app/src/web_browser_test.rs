#[cfg(test)]
mod tests {
    use std::net::TcpStream;
    use std::path::{Path, PathBuf};

    use dx_site_browser::{Browser, wait_for};
    use dx_testing::WebServer;
    use std::env;

    const APP: &str = "javascript/tests/fixtures/web_app/app";
    const FIREFOX: &str = "DX_FIREFOX";
    const SERVE: &str = "DX_WEB_SERVE";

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
        let scratch = dx_test_scratch::tempdir("web-relocated");
        let relocated = scratch.path();
        dx_testing::copy_tree(&root, relocated);
        let server = serve(relocated);
        let profile_scratch = dx_test_scratch::tempdir("firefox-profile");
        let profile = profile_scratch.path();
        let mut browser = Browser::start(&firefox_binary(), profile, dx_test_wait::time_left())
            .expect("start Firefox for the web app");
        browser.navigate(&server.url("/")).expect("load the app");
        assert!(
            wait_for(
                &mut browser,
                "return document.getElementById('proof').textContent !== 'loading' && document.getElementById('asset').textContent !== 'loading'",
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
