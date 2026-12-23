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
        fs::read_to_string(dx_testing::env_file(var)).expect("read the TypeDoc JSON")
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
    fn the_rule_takes_nothing_from_a_package_json_or_its_readme() {
        let stock = read("DX_HOSTILE_CONTROL_BASE");
        let docs = read("DX_HOSTILE_TYPEDOC");
        for text in ["DX_SENTINEL_README", "\"packageName\": \"hostile\""] {
            assert!(stock.contains(text), "control lacks {text}");
            assert!(!docs.contains(text), "the docs hold {text}");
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
