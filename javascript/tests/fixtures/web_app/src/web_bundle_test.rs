#[cfg(test)]
mod tests {
    use dx_testing::WebServer;
    use std::env;
    use std::fs;
    use std::path::PathBuf;

    const APP: &str = "javascript/tests/fixtures/web_app/app";
    const PACKAGE: &str = "javascript/tests/fixtures/web_app/bundle";
    const SERVE: &str = "DX_WEB_SERVE";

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
                "config": "{ \"mode\": \"release\" }\n",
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
        let root_arg = format!("--root={}", root.to_string_lossy());
        let server = WebServer::start(&dx_testing::resolve_runfiles(&rel), &[&root_arg]);
        let response = dx_testing::http::request(server.port, "GET", "/wasm_hello_web.js");
        assert_eq!(
            (
                response.status,
                response.header("content-type"),
                response.body == fs::read(staged("wasm_hello_web.js")).expect("readable bundle"),
            ),
            (200, Some("text/javascript; charset=utf-8"), true),
        );
        server.stop();
    }
}
