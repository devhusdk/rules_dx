#[cfg(test)]
mod tests {
    use dx_testing::js::exported_functions;
    use std::fs;
    use std::path::PathBuf;

    const PACKAGE: &str = "javascript/tests/fixtures/web_app/app";

    fn staged(name: &str) -> PathBuf {
        let path = dx_testing::resolve_runfiles(&format!("{PACKAGE}/{name}"));
        assert!(path.exists(), "missing staged file: {name}");
        path
    }

    #[test]
    fn index_stages_unchanged() {
        assert_eq!(
            fs::read_to_string(staged("index.html")).expect("readable index"),
            fs::read_to_string(dx_testing::resolve_runfiles(
                "javascript/tests/fixtures/web_app/index.html"
            ))
            .expect("readable source index"),
        );
    }

    #[test]
    fn manifest_describes_the_outputs() {
        let manifest: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(staged("manifest.json")).expect("readable manifest"),
        )
        .expect("manifest.json is JSON");
        assert_eq!(
            manifest,
            serde_json::json!({
                "entry": "wasm_hello_web.js",
                "threads": false,
                "version": 1,
                "wasm": "wasm_hello_web_bg.wasm",
            })
        );
    }

    #[test]
    fn entry_exports_the_crate_functions() {
        let js = fs::read_to_string(staged("wasm_hello_web.js")).expect("readable entry");
        assert_eq!(exported_functions(&js), ["greet", "add", "add_via_snippet"]);
    }

    #[test]
    fn wasm_has_module_magic() {
        let bytes = fs::read(staged("wasm_hello_web_bg.wasm")).expect("readable wasm");
        assert!(bytes.len() > 8, "wasm is suspiciously small");
        assert_eq!(&bytes[0..4], b"\0asm", "wasm is missing the module magic");
        assert_eq!(
            &bytes[4..8],
            &[1, 0, 0, 0],
            "wasm has an unexpected version"
        );
    }

    #[test]
    fn snippets_stage_the_inline_module() {
        let snippets = staged("snippets");
        assert!(snippets.is_dir(), "snippets must stage as a directory");
        let mut entries: Vec<_> = fs::read_dir(&snippets)
            .expect("read snippets")
            .map(|entry| entry.expect("dir entry").file_name())
            .collect();
        entries.sort();
        assert_eq!(entries.len(), 1, "unexpected snippet layout: {entries:?}");
        let inline = fs::read_to_string(snippets.join(&entries[0]).join("inline0.js"))
            .expect("readable inline snippet");
        assert_eq!(exported_functions(&inline), ["snippet_add"]);
    }

    #[test]
    fn asset_serves_declared_content() {
        let asset = fs::read_to_string(staged("assets/data.txt")).expect("readable asset");
        assert_eq!(asset, "dx web asset\n", "unexpected asset content");
    }

    #[test]
    fn declarations_are_not_served() {
        let root = staged("index.html").parent().expect("parent").to_path_buf();
        assert!(
            !root.join("wasm_hello_web.d.ts").exists(),
            "types must not stage"
        );
    }

    #[test]
    fn tree_relocates_to_a_plain_directory() {
        let root = staged("index.html").parent().expect("parent").to_path_buf();
        let scratch = dx_test_scratch::tempdir("web-app");
        let dest = scratch.path();
        dx_testing::copy_tree(&root, dest);
        assert!(
            dest.join("index.html").is_file(),
            "relocated index is missing"
        );
        assert!(
            dest.join("wasm_hello_web.js").is_file(),
            "relocated entry is missing"
        );
        let bytes = fs::read(dest.join("wasm_hello_web_bg.wasm")).expect("relocated wasm");
        assert_eq!(&bytes[0..4], b"\0asm", "relocated wasm lost its magic");
        assert!(
            dest.join("snippets").is_dir(),
            "relocated snippets are missing"
        );
        assert_eq!(
            fs::read_to_string(dest.join("assets/data.txt")).expect("relocated asset"),
            "dx web asset\n",
            "relocated asset changed",
        );
    }
}
