#[cfg(test)]
mod tests {
    use std::fs;

    const OUT: &str = "javascript/tests/fixtures/web_app/bundle_esbuild";
    const STAGED: &str = "javascript/tests/fixtures/web_app/app_bundler/";

    fn output(name: &str) -> String {
        let path = dx_testing::resolve_runfiles(&format!("{OUT}/{name}"));
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("unreadable {name}: {err}"))
    }

    fn meta() -> serde_json::Value {
        serde_json::from_str(&output("meta.json")).expect("meta.json is JSON")
    }

    #[test]
    fn bundle_inlines_the_companion_and_keeps_the_wasm_external() {
        let meta = meta();
        let outputs = meta["outputs"].as_object().expect("metafile outputs");
        let bundles: Vec<(&str, Vec<String>, Vec<&str>)> = outputs
            .iter()
            .map(|(path, out)| {
                let imports = out["imports"]
                    .as_array()
                    .expect("output imports")
                    .iter()
                    .map(|import| {
                        format!(
                            "{} external={}",
                            import["path"].as_str().expect("import path"),
                            import["external"]
                        )
                    })
                    .collect();
                let exports = out["exports"]
                    .as_array()
                    .expect("output exports")
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .filter(|name| !name.starts_with("__"))
                    .collect();
                (
                    path.rsplit('/').next().expect("output name"),
                    imports,
                    exports,
                )
            })
            .collect();
        assert_eq!(
            bundles,
            [(
                "wasm_hello_bundler.js",
                vec!["./wasm_hello_bundler_bg.wasm external=true".to_owned()],
                vec!["add", "add_via_snippet", "greet"],
            )]
        );
    }

    #[test]
    fn metafile_inputs_stay_in_the_staged_tree() {
        let meta = meta();
        let inputs = meta["inputs"].as_object().expect("metafile inputs");
        let (staged, escaped): (Vec<_>, Vec<_>) = inputs
            .keys()
            .map(|input| input.split_once(STAGED).map(|pair| pair.1).ok_or(input))
            .partition(Result::is_ok);
        let mut staged: Vec<String> = staged
            .into_iter()
            .flatten()
            .map(|rel| match rel.strip_prefix("snippets/") {
                Some(rest) => format!(
                    "snippets/*/{}",
                    rest.rsplit('/').next().expect("snippet file")
                ),
                None => rel.to_owned(),
            })
            .collect();
        staged.sort();
        let escaped: Vec<&String> = escaped.into_iter().filter_map(Result::err).collect();
        assert_eq!(
            (staged, escaped),
            (
                vec![
                    "snippets/*/inline0.js".to_owned(),
                    "wasm_hello_bundler.js".to_owned(),
                    "wasm_hello_bundler_bg.js".to_owned(),
                ],
                Vec::new()
            )
        );
    }
}
