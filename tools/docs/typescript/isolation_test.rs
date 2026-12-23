#[cfg(test)]
mod tests {
    use documentation_ir::{decode_shard, validate_shard};
    use std::fs;

    const MARKERS: [&str; 3] = [
        "DX_SENTINEL_TSCONFIG",
        "DX_SENTINEL_BASE",
        "DX_SENTINEL_PACKAGE",
    ];

    fn read(var: &str) -> String {
        fs::read_to_string(dx_testing::env_file(var)).expect("read the TypeDoc output")
    }

    #[test]
    fn the_stock_cli_loads_every_fixture_plugin() {
        for (var, marker) in [
            ("DX_HOSTILE_CONTROL_TSCONFIG", MARKERS[0]),
            ("DX_HOSTILE_CONTROL_BASE", MARKERS[1]),
            ("DX_HOSTILE_CONTROL_PACKAGE", MARKERS[2]),
        ] {
            assert!(read(var).contains(marker), "control {var} lacks {marker}");
        }
    }

    #[test]
    fn the_rule_loads_no_plugin() {
        let docs = read("DX_HOSTILE_TYPEDOC");
        for marker in MARKERS {
            assert!(!docs.contains(marker), "plugin ran: {marker}");
        }
        assert!(docs.contains("\"hostile\""));
    }

    #[test]
    fn a_declared_package_json_readme_and_link_reach_the_docs() {
        let docs = read("DX_DECLARED_TYPEDOC");
        for text in [
            "\"packageName\": \"declared-pkg\"",
            "\"packageVersion\": \"1.2.3\"",
            "DX_DECLARED_README",
            "\"2\": \"notes.md\"",
        ] {
            assert!(docs.contains(text), "the docs lack {text}: {docs}");
        }
    }

    #[test]
    fn a_signature_with_an_unexported_type_fails() {
        assert_eq!(read("DX_UNEXPORTED_EXIT").trim(), "4");
        let output = [read("DX_UNEXPORTED_STDERR"), read("DX_UNEXPORTED_STDOUT")].concat();
        assert!(
            output.contains("referenced by reveal but not included in the documentation"),
            "{output}"
        );
    }

    #[test]
    fn undeclared_files_change_nothing() {
        assert_eq!(read("DX_UNDECLARED"), read("DX_ALONE"));
    }

    #[test]
    fn an_undeclared_package_is_not_documented() {
        let docs = read("DX_PACKAGES_UNDECLARED");
        assert_eq!(docs, read("DX_PACKAGES_ALONE"));
        assert!(docs.contains("Names the package."), "{docs}");
    }

    #[test]
    fn a_declared_symlink_to_an_undeclared_file_is_documented() {
        for var in ["DX_ALIAS_ALONE", "DX_ALIAS_GLOB"] {
            let docs = read(var);
            assert!(docs.contains("\"name\": \"linked\""), "{var}: {docs}");
        }
    }

    #[test]
    fn a_target_of_an_external_repository_is_documented() {
        for (var, name) in [
            ("DX_EXTERNAL_ROOT", "rootPlace"),
            ("DX_EXTERNAL_NESTED", "nestedPlace"),
        ] {
            let docs = read(var);
            assert!(docs.contains(name), "{var}: {docs}");
        }
    }

    #[test]
    fn the_rule_ignores_consumer_output_options() {
        let json = dx_testing::env_file("DX_HOSTILE_TYPEDOC");
        let dir = json.parent().expect("output directory");
        assert!(!dir.join("html").exists(), "typedocOptions.out was honored");
        assert!(!dir.join("index.html").exists());
    }

    #[test]
    fn the_hostile_shard_is_valid() {
        let bytes = fs::read(dx_testing::env_file("DX_HOSTILE_SHARD")).expect("read the shard");
        let shard = decode_shard(&bytes).expect("the shard decodes");
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(shard.package, "hostile");
        assert!(!shard.symbols.is_empty(), "the shard has no symbols");
    }
}
