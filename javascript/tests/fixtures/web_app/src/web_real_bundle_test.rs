#[cfg(test)]
mod tests {
    use std::fs;

    const OUT: &str = "javascript/tests/fixtures/web_app/bundle_esbuild";
    const STAGED: &str = "javascript/tests/fixtures/web_app/app_bundler/";

    fn output(name: &str) -> String {
        let path = dx_testing::resolve_runfiles(&format!("{OUT}/{name}"));
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("unreadable {name}: {err}"))
    }

    #[test]
    fn bundle_inlines_the_companion() {
        let bundle = output("wasm_hello_bundler.js");
        assert!(
            !bundle.contains("./wasm_hello_bundler_bg.js"),
            "companion must be inlined"
        );
        assert!(bundle.contains("greet"), "bundle lost the bindings");
        assert!(
            bundle.contains("wasm_hello_bundler_bg.wasm"),
            "bundle must still reference the wasm"
        );
    }

    #[test]
    fn metafile_inputs_stay_in_the_staged_tree() {
        let meta: serde_json::Value =
            serde_json::from_str(&output("meta.json")).expect("meta.json is JSON");
        let inputs = meta["inputs"].as_object().expect("metafile inputs");
        let escaped: Vec<&String> = inputs
            .keys()
            .filter(|input| !input.contains(STAGED))
            .collect();
        assert!(
            escaped.is_empty(),
            "inputs must resolve from {STAGED}: {escaped:?}"
        );
        let staged: Vec<&str> = inputs
            .keys()
            .filter_map(|input| input.split_once(STAGED).map(|pair| pair.1))
            .collect();
        assert!(
            staged.contains(&"wasm_hello_bundler_bg.js"),
            "the companion must be a bundle input: {staged:?}"
        );
        assert!(
            staged.iter().any(|rel| rel.starts_with("snippets/")),
            "the snippets must be bundle inputs: {staged:?}"
        );
    }
}
