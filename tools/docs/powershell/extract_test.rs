#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::process::Command;

    use documentation_ir::proto::{DocIr, Symbol};
    use documentation_ir::{decode_shard, encode_shard, validate_shard};
    use shard_test_support::extension;

    const LEDGER_DIR: &str = "tools/docs/powershell/fixture/Ledger";

    fn read_shard(var: &str) -> (Vec<u8>, DocIr) {
        let bytes = fs::read(dx_testing::env_file(var)).expect("read the shard");
        let shard = decode_shard(&bytes).expect("the shard decodes");
        (bytes, shard)
    }

    fn ledger() -> DocIr {
        read_shard("DX_LEDGER_SHARD").1
    }

    fn symbol<'shard>(shard: &'shard DocIr, name: &str) -> &'shard Symbol {
        shard_test_support::symbol(shard, &format!("powershell:{}:{name}", shard.package))
            .expect("symbol lookup")
    }

    fn assert_config(value: &str, manifest: &str, version: &str) {
        let prefix = format!("manifest={manifest};module_version={version};pwsh=");
        let rest = value
            .strip_prefix(&prefix)
            .expect("config must start with the prefix");
        let (pwsh, api) = rest.split_once(';').expect("config has an api part");
        assert_eq!(api, "api=dx.powershell.api/1", "api part of {value:?}");
        let parts: Vec<&str> = pwsh.split('.').collect();
        assert!(
            parts.len() == 3
                && parts
                    .iter()
                    .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())),
            "pwsh version {pwsh:?} is not major.minor.patch"
        );
    }

    #[test]
    fn the_ledger_shard_lists_exactly_the_exported_functions() {
        let shard = ledger();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(shard.language, "powershell");
        assert_eq!(shard.package, "Ledger");
        let ids: Vec<&str> = shard.symbols.iter().map(|sym| sym.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "powershell:Ledger:Add-LedgerEntry",
                "powershell:Ledger:Get-LedgerBalance",
                "powershell:Ledger:Remove-LedgerEntry",
                "powershell:Ledger:Test-LedgerBalance",
            ],
            "private and unexported functions must be absent"
        );
    }

    #[test]
    fn a_function_with_two_parameter_sets_renders_both() {
        let shard = ledger();
        let add = symbol(&shard, "Add-LedgerEntry");
        assert_eq!(
            add.signature_text,
            "Add-LedgerEntry [-Ledger] <object> [-Amount] <int> [-Memo <string>] [<CommonParameters>]\n\
         Add-LedgerEntry [-Ledger] <object> [-Amount] <int> -Transfer -Account <string> [<CommonParameters>]"
        );
        assert_eq!(
            add.doc_markdown,
            "Adds one entry to a ledger.\n\nAppends the entry at the end of the ledger and returns it.\nAmounts are in the smallest currency unit."
        );
        let params: Vec<(&str, &str, &str)> = add
            .params
            .iter()
            .map(|param| {
                (
                    param.name.as_str(),
                    param.r#type.as_str(),
                    param.doc.as_str(),
                )
            })
            .collect();
        assert_eq!(
            params,
            [
                ("Ledger", "object", "The ledger to append to."),
                ("Amount", "int", "The amount in the smallest currency unit."),
                ("Memo", "string", "A free-text note stored with the entry."),
                (
                    "Transfer",
                    "switch",
                    "Records the entry as a transfer between two accounts."
                ),
                ("Account", "string", "The counter account of a transfer."),
            ]
        );
        let returns = add.returns.as_ref().expect("returns");
        assert_eq!(returns.r#type, "pscustomobject");
        assert_eq!(returns.doc, "The entry that was added.");
        assert_eq!(
            add.examples,
            ["Add-LedgerEntry -Ledger $ledger -Amount 250\n\nAdds an entry of 250."]
        );
        let keys: Vec<&str> = add.extensions.iter().map(|ext| ext.key.as_str()).collect();
        assert_eq!(keys, ["powershell.aliases", "powershell.config"]);
        assert_eq!(
            extension(add, "powershell.aliases").expect("extension lookup"),
            Some("ale")
        );
    }

    #[test]
    fn help_at_the_end_of_the_body_is_read() {
        let shard = ledger();
        let balance = symbol(&shard, "Get-LedgerBalance");
        assert_eq!(
            balance.signature_text,
            "Get-LedgerBalance [-Ledger] <object> [<CommonParameters>]"
        );
        assert_eq!(
            balance.doc_markdown,
            "Sums every entry of a ledger.\n\nThe help for this function sits at the end of its body."
        );
        assert_eq!(balance.params[0].doc, "The ledger to sum.");
        assert_eq!(
            balance.returns.as_ref().map(|ret| ret.r#type.as_str()),
            Some("int")
        );
        assert_eq!(
            extension(balance, "powershell.incomplete").expect("extension lookup"),
            None
        );
    }

    #[test]
    fn a_function_without_help_is_marked_incomplete() {
        let shard = ledger();
        let remove = symbol(&shard, "Remove-LedgerEntry");
        assert_eq!(
            remove.signature_text,
            "Remove-LedgerEntry [[-Ledger] <Object>] [[-Index] <Object>]"
        );
        assert_eq!(remove.doc_markdown, "");
        assert_eq!(remove.returns, None);
        assert_eq!(
            extension(remove, "powershell.incomplete").expect("extension lookup"),
            Some("help")
        );
    }

    #[test]
    fn a_crlf_source_maps_to_lf_text() {
        let shard = ledger();
        let test = symbol(&shard, "Test-LedgerBalance");
        assert_eq!(
            test.doc_markdown,
            "Tells whether a ledger sums to zero.\n\nThis file uses CRLF line endings.\nThe description has two lines."
        );
        assert_eq!(
            test.signature_text,
            "Test-LedgerBalance [-Ledger] <object> [[-Tolerance] <int>] [<CommonParameters>]"
        );
        assert_eq!(
            extension(test, "powershell.incomplete").expect("extension lookup"),
            Some("params=Tolerance")
        );
        let source = fs::read(dx_testing::resolve_runfiles(&format!(
            "{LEDGER_DIR}/Public/Test-LedgerBalance.ps1"
        )))
        .expect("read the CRLF source");
        assert!(
            source.windows(2).any(|pair| pair == b"\r\n"),
            "the fixture must keep CRLF"
        );
    }

    #[test]
    fn every_source_line_points_at_its_function_keyword() {
        for var in ["DX_LEDGER_SHARD", "DX_SCOPED_SHARD", "DX_TALLY_SHARD"] {
            let (_, shard) = read_shard(var);
            for symbol in &shard.symbols {
                let source = symbol.source.as_ref().expect("a source");
                assert!(!source.generated, "{} is generated", source.file);
                assert!(
                    source.file.starts_with("tools/docs/powershell/fixture/"),
                    "{} is not repo-relative",
                    source.file
                );
                let text = fs::read_to_string(dx_testing::resolve_runfiles(&source.file))
                    .expect("read the source");
                let name = symbol.id.rsplit(':').next().expect("a name");
                let line = text
                    .lines()
                    .nth(
                        usize::try_from(source.line)
                            .expect("line fits")
                            .saturating_sub(1),
                    )
                    .expect("the line exists");
                let trimmed = line.trim_end_matches('\r');
                let bare = trimmed.replacen("function script:", "function ", 1);
                assert_eq!(
                    bare,
                    format!("function {name} {{"),
                    "{}:{}",
                    source.file,
                    source.line
                );
            }
        }
    }

    #[test]
    fn the_tally_shard_uses_literal_exports_and_its_own_config() {
        let (_, tally) = read_shard("DX_TALLY_SHARD");
        let ids: Vec<&str> = tally.symbols.iter().map(|sym| sym.id.as_str()).collect();
        assert_eq!(ids, ["powershell:Tally:Add-Tally"]);
        let add = &tally.symbols[0];
        assert_eq!(
            add.signature_text,
            "Add-Tally [[-Name] <string>] [[-Count] <int>]"
        );
        assert_eq!(add.examples, ["Add-Tally -Name votes -Count 2"]);
        let tally_config = extension(add, "powershell.config")
            .expect("extension lookup")
            .expect("tally config");
        assert_config(tally_config, "", "");
        let shard = ledger();
        let ledger_config = extension(symbol(&shard, "Add-LedgerEntry"), "powershell.config")
            .expect("extension lookup")
            .expect("ledger config");
        assert_config(ledger_config, &format!("{LEDGER_DIR}/Ledger.psd1"), "1.4.0");
        assert_ne!(tally_config, ledger_config);
    }

    #[test]
    fn scope_qualified_functions_use_bare_names_and_skip_global_and_private() {
        let (_, scoped) = read_shard("DX_SCOPED_SHARD");
        let ids: Vec<&str> = scoped.symbols.iter().map(|sym| sym.id.as_str()).collect();
        assert_eq!(ids, ["powershell:Scoped:Get-ScopedValue"]);
        assert_eq!(
            scoped.symbols[0].signature_text,
            "Get-ScopedValue [[-Name] <string>]"
        );
    }

    #[test]
    fn re_encoding_a_shard_is_byte_identical() {
        for var in ["DX_LEDGER_SHARD", "DX_SCOPED_SHARD", "DX_TALLY_SHARD"] {
            let (bytes, shard) = read_shard(var);
            assert_eq!(encode_shard(&shard).expect("encodes"), bytes, "{var}");
        }
    }

    #[test]
    fn the_mapper_fails_without_writing_on_bad_api_json() {
        let mapper = dx_testing::env_file("DX_POWERSHELL_EXTRACT");
        let scratch = dx_test_scratch::tempdir("bad_api");
        let dir = scratch.path();
        for (name, json) in [
            (
                "schema",
                r#"{"schema":"dx.powershell.api/9","pwsh":"7.5.4","files":[]}"#,
            ),
            ("malformed", "{"),
            (
                "dynamic",
                r#"{"schema":"dx.powershell.api/1","pwsh":"7.5.4","manifest":null,"files":[{"rel":"m.psm1","functions":[{"name":"Get-A","line":1,"help":null,"cmdlet_binding":null,"output_types":[],"aliases":[],"params":[]}],"exports":{"kind":"dynamic","functions":[]},"unresolved_uses":[]}]}"#,
            ),
            (
                "empty",
                r#"{"schema":"dx.powershell.api/1","pwsh":"7.5.4","manifest":null,"files":[]}"#,
            ),
        ] {
            let input = dir.join(format!("{name}.json"));
            let out = dir.join(format!("{name}.ir.pb"));
            fs::write(&input, json).expect("write the input");
            let run = Command::new(&mapper)
                .arg("powershell_extract")
                .arg("--api")
                .arg(&input)
                .arg("--out")
                .arg(&out)
                .args(["--package", "Demo"])
                .run_output()
                .expect("run the mapper");
            assert_eq!(run.status.code(), Some(1i32), "{name}");
            let stderr = String::from_utf8_lossy(&run.stderr);
            assert!(
                stderr.starts_with("powershell_extract: "),
                "{name}: {stderr}"
            );
            assert!(!out.exists(), "{name}: the mapper wrote {}", out.display());
        }
        let usage = Command::new(&mapper)
            .arg("powershell_extract")
            .args(["--api", "x.json"])
            .run_output()
            .expect("run the mapper");
        dx_testing::assert_exit_code(&usage, 2);
    }

    #[test]
    fn another_subcommand_is_a_usage_error() {
        let output = Command::new(dx_testing::env_file("DX_POWERSHELL_EXTRACT"))
            .arg("other")
            .run_output()
            .expect("run powershell_extract");
        dx_testing::assert_exit_code(&output, 2);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "powershell_extract: the first argument must be powershell_extract\n"
        );
    }
}
