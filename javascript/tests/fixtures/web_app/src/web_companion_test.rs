#[cfg(test)]
mod tests {
    use dx_testing::js::{exported_functions, import_specifiers};
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    const PACKAGE: &str = "javascript/tests/fixtures/web_app/app_bundler";

    fn staged(name: &str) -> PathBuf {
        let path = dx_testing::resolve_runfiles(&format!("{PACKAGE}/{name}"));
        assert!(path.exists(), "missing staged file: {name}");
        path
    }

    fn module_imports(module: &str, path: &Path) -> Vec<String> {
        let text = fs::read_to_string(path).expect("readable module");
        let dir = Path::new(module).parent().unwrap_or_else(|| Path::new(""));
        import_specifiers(&text)
            .into_iter()
            .map(|specifier| {
                let target = dir.join(specifier.strip_prefix("./").expect("relative import"));
                target.to_string_lossy().replace('\\', "/")
            })
            .collect()
    }

    #[test]
    fn every_import_from_the_entry_resolves_to_a_staged_file() {
        let mut queue = vec!["wasm_hello_bundler.js".to_owned()];
        let mut reached = BTreeSet::new();
        while let Some(module) = queue.pop() {
            if !reached.insert(module.clone()) {
                continue;
            }
            let path = staged(&module);
            if path.extension().is_some_and(|ext| ext == "js") {
                queue.extend(module_imports(&module, &path));
            }
        }
        let shape: Vec<String> = reached
            .iter()
            .map(|module| match module.split_once("snippets/") {
                Some((_, rest)) => format!(
                    "snippets/*/{}",
                    rest.rsplit('/').next().expect("snippet file")
                ),
                None => module.clone(),
            })
            .collect();
        assert_eq!(
            shape,
            [
                "snippets/*/inline0.js",
                "wasm_hello_bundler.js",
                "wasm_hello_bundler_bg.js",
                "wasm_hello_bundler_bg.wasm",
            ]
        );
    }

    #[test]
    fn companion_exports_the_crate_functions() {
        let companion =
            fs::read_to_string(staged("wasm_hello_bundler_bg.js")).expect("readable companion");
        let public: Vec<&str> = exported_functions(&companion)
            .into_iter()
            .filter(|name| !name.starts_with("__"))
            .collect();
        assert_eq!(public, ["greet", "add", "add_via_snippet"]);
    }
}
