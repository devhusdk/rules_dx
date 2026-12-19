#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::Command;

    use documentation_ir::proto::DocIr;
    use documentation_ir::{decode_shard, validate_shard};
    use std::fs;

    fn fixture() -> DocIr {
        let bytes =
            fs::read(dx_testing::env_file("DX_FIXTURE_SHARD")).expect("read the fixture shard");
        decode_shard(&bytes).expect("the fixture shard decodes")
    }

    #[test]
    fn the_fixture_shard_is_valid_and_prefixed() {
        let shard = fixture();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(shard.language, "typescript");
        assert_eq!(shard.package, "geometry");
        assert!(!shard.symbols.is_empty(), "the shard has no symbols");
        for symbol in &shard.symbols {
            assert!(
                symbol.id.starts_with("typescript:geometry:"),
                "{}",
                symbol.id
            );
        }
    }

    #[test]
    fn overloads_are_numbered_and_reexports_link_back() {
        let shard = fixture();
        let ids: Vec<&str> = shard.symbols.iter().map(|sym| sym.id.as_str()).collect();
        assert!(
            ids.contains(&"typescript:geometry:scale#1")
                && ids.contains(&"typescript:geometry:scale#2"),
            "the overloads of scale are numbered: {ids:?}"
        );
        let first = shard
            .symbols
            .iter()
            .find(|sym| sym.id == "typescript:geometry:scale#1")
            .expect("the first overload");
        let aliases = first
            .relations
            .as_ref()
            .map(|rel| rel.reexported_as.clone());
        assert_eq!(
            aliases,
            Some(vec!["typescript:geometry:resize".to_owned()]),
            "the first overload lists the re-export alias"
        );
        assert!(!ids.contains(&"typescript:geometry:resize"));
    }

    #[test]
    fn sources_are_repo_relative() {
        let shard = fixture();
        for symbol in &shard.symbols {
            let source = symbol.source.as_ref().expect("every symbol has a source");
            assert!(
                source
                    .file
                    .starts_with("tools/docs/typescript/fixture/src/"),
                "{}: {}",
                symbol.id,
                source.file
            );
            assert!(!source.generated);
            assert!(source.line > 0);
        }
    }

    fn run_extract(dir: &Path, typedoc: &Path) -> (i32, String) {
        let output = Command::new(dx_testing::env_file("DX_TYPESCRIPT_EXTRACT"))
            .arg("typescript_extract")
            .args(["--typedoc"])
            .arg(typedoc)
            .args(["--package", "geometry", "--out", "shard.ir.pb"])
            .current_dir(dir)
            .run_output()
            .expect("run typescript_extract");
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }

    #[test]
    fn the_binary_rejects_a_wrong_schema_version_and_writes_no_shard() {
        let dir_tmp = dx_test_scratch::tempdir("ts-extract");
        let dir = dir_tmp.path().to_path_buf();
        let json =
            fs::read_to_string(dx_testing::env_file("DX_FIXTURE_TYPEDOC")).expect("typedoc json");
        assert!(json.contains("\"schemaVersion\": \"2.0\""));
        let old = dir.join("old.json");
        fs::write(
            &old,
            json.replace("\"schemaVersion\": \"2.0\"", "\"schemaVersion\": \"1.0\""),
        )
        .expect("write");
        let (old_code, old_stderr) = run_extract(&dir, &old);
        assert_eq!(old_code, 1i32, "{old_stderr}");
        assert!(old_stderr.contains("schemaVersion '1.0'"), "{old_stderr}");
        assert!(!dir.join("shard.ir.pb").exists());
        let (code, stderr) = run_extract(&dir, &dx_testing::env_file("DX_FIXTURE_TYPEDOC"));
        assert_eq!(code, 0i32, "{stderr}");
        assert!(dir.join("shard.ir.pb").exists());
    }

    #[test]
    fn namespaces_merged_with_values_get_their_own_ids() {
        let shard = fixture();
        let ids: Vec<&str> = shard.symbols.iter().map(|sym| sym.id.as_str()).collect();
        for id in [
            "typescript:geometry:Canvas",
            "typescript:geometry:Canvas#namespace",
            "typescript:geometry:Canvas#namespace.Options",
            "typescript:geometry:draw",
            "typescript:geometry:draw#namespace",
            "typescript:geometry:draw#namespace.lineWidth",
        ] {
            assert!(ids.contains(&id), "{id} is missing: {ids:?}");
        }
    }

    #[test]
    fn another_subcommand_is_a_usage_error() {
        let output = Command::new(dx_testing::env_file("DX_TYPESCRIPT_EXTRACT"))
            .arg("other")
            .run_output()
            .expect("run typescript_extract");
        dx_testing::assert_exit_code(&output, 2);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "typescript_extract: the first argument must be typescript_extract\n"
        );
    }
}
