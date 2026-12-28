use quality_manifest::yaml_index::strict_yaml;

pub fn check_config(text: &str) -> Result<(), String> {
    for doc in strict_yaml("buf config", text, &[])? {
        for pointer in doc.pointers.keys() {
            let parts: Vec<&str> = pointer.split('/').skip(1).collect();
            let deps = match *parts.as_slice() {
                ["deps", _, ..] => Some("deps"),
                ["modules", _, "deps", _, ..] => Some("modules[].deps"),
                _ => None,
            };
            if let Some(key) = deps {
                return Err(format!(
                    "buf config may not list {key}: dx runs buf offline, so declare imported protos as proto_library deps instead"
                ));
            }
        }
    }
    Ok(())
}

pub fn module_paths(text: &str) -> Result<Vec<String>, String> {
    let keys: Vec<String> = strict_yaml("buf config", text, &[])?
        .iter()
        .flat_map(|doc| doc.pointers.keys())
        .filter(|pointer| pointer.starts_with("/modules/") && pointer.ends_with("/path"))
        .cloned()
        .collect();
    let captured: Vec<&str> = keys.iter().map(String::as_str).collect();
    Ok(strict_yaml("buf config", text, &captured)?
        .into_iter()
        .flat_map(|doc| doc.captured.into_values())
        .map(|path| {
            path.trim_start_matches("./")
                .trim_end_matches('/')
                .to_owned()
        })
        .filter(|path| !matches!(path.as_str(), "" | "."))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{check_config, module_paths};

    fn refused(text: &str, needle: &str) {
        let err = check_config(text).expect_err(text);
        assert!(err.contains(needle), "{text:?}: {err}");
    }

    #[test]
    fn module_folders_below_the_config_are_listed() {
        let text = "version: v2\nmodules:\n  - path: proto\n  - path: ./vendor/\n  - path: .\n";
        assert_eq!(
            module_paths(text),
            Ok(vec!["proto".to_owned(), "vendor".to_owned()])
        );
        assert_eq!(module_paths("version: v1\n"), Ok(Vec::new()));
    }

    #[test]
    fn v1_deps_are_refused() {
        refused(
            "version: v1\ndeps:\n  - buf.build/googleapis/googleapis\n",
            "may not list deps",
        );
        refused(
            "version: v1\ndeps: [buf.build/acme/petapis]\n",
            "may not list deps",
        );
    }

    #[test]
    fn v2_deps_are_refused() {
        refused(
            "version: v2\ndeps:\n  - buf.build/googleapis/googleapis\n",
            "may not list deps",
        );
        refused(
            "version: v2\nmodules:\n  - path: proto\n  - path: vendor\n    deps:\n      - buf.build/acme/petapis\n",
            "modules[].deps",
        );
        refused(
            "version: v2\n---\ndeps: [buf.build/acme/petapis]\n",
            "may not list deps",
        );
    }

    #[test]
    fn configs_without_deps_pass() {
        check_config("version: v1\nlint:\n  use: [STANDARD]\n").expect("v1");
        check_config("version: v2\nmodules:\n  - path: proto\nlint:\n  use: [STANDARD]\n")
            .expect("v2");
        check_config("version: v2\ndeps: []\nmodules:\n  - path: proto\n    deps: []\n")
            .expect("empty deps");
        check_config("version: v2\ndeps:\n").expect("null deps");
        check_config("\u{feff}version: v2\n").expect("bom");
        check_config("").expect("empty");
    }

    #[test]
    fn aliases_merge_keys_tags_and_bad_yaml_are_refused() {
        refused(
            "base: &d [buf.build/acme/petapis]\nversion: v2\ndeps: *d\n",
            "aliases",
        );
        refused(
            "version: v2\nmodules:\n  - <<: {deps: [buf.build/acme/petapis]}\n    path: proto\n",
            "merge keys",
        );
        refused("version: !!str v2\n", "tags");
        refused("deps: [\n", "not valid YAML");
    }
}
