#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use documentation_ir::proto::{DocIr, Symbol, SymbolKind};
    use documentation_ir::{decode_shard, validate_shard};
    use shard_test_support::{extension, shard};

    const PREFIX: &str = "go:example.com/ledger/money:";
    const SOURCE: &str = "tools/docs/go/fixture/money.go";

    fn symbol<'input>(shard: &'input DocIr, name: &str) -> &'input Symbol {
        shard_test_support::symbol(shard, &format!("{PREFIX}{name}")).unwrap()
    }

    #[test]
    fn the_fixture_shard_maps_every_shape() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(shard.language, "go");
        assert_eq!(shard.package, "example.com/ledger/money");
        for (name, kind) in [
            ("money", SymbolKind::Module),
            ("Amount", SymbolKind::Class),
            ("Account", SymbolKind::Class),
            ("Account.Deposit", SymbolKind::Method),
            ("Account.Owner", SymbolKind::Field),
            ("Cents", SymbolKind::TypeAlias),
            ("Currency", SymbolKind::Class),
            ("DefaultCurrency", SymbolKind::Variable),
            ("ErrOverdrawn", SymbolKind::Variable),
            ("EUR", SymbolKind::Constant),
            ("USD", SymbolKind::Constant),
            ("MaxAmount", SymbolKind::Constant),
            ("Ledger", SymbolKind::Interface),
            ("Ledger.Find", SymbolKind::Method),
            ("NewAccount", SymbolKind::Function),
            ("Pair", SymbolKind::Class),
            ("Pair.Key", SymbolKind::Field),
            ("Sum", SymbolKind::Function),
        ] {
            assert_eq!(symbol(&shard, name).kind(), kind, "{name}");
        }
        let ids: Vec<&str> = shard.symbols.iter().map(|text| text.id.as_str()).collect();
        for hidden in ["audit", "balance", "round", "WindowsOnly"] {
            assert!(
                !ids.iter().any(|id| id.ends_with(hidden)),
                "{hidden} leaked: {ids:?}"
            );
        }
    }

    #[test]
    fn signatures_docs_and_sources_come_from_go_doc() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        let deposit = symbol(&shard, "Account.Deposit");
        assert_eq!(
            deposit.signature_text,
            "func (a *Account) Deposit(amount Amount)"
        );
        assert_eq!(
            deposit.doc_markdown,
            "Deposit adds an amount to the balance."
        );
        let source = deposit.source.as_ref().expect("a source");
        assert_eq!((source.file.as_str(), source.line), (SOURCE, 47));
        assert!(!source.generated);
        assert_eq!(
            deposit.relations.as_ref().expect("relations").member_of,
            vec![format!("{PREFIX}Account")]
        );
        let sum = symbol(&shard, "Sum");
        assert_eq!(sum.signature_text, "func Sum[T ~int64](values ...T) T");
        let account = symbol(&shard, "Account");
        assert!(account.signature_text.contains("unexported fields"));
        assert!(!account.signature_text.contains("balance"));
        let usd = symbol(&shard, "USD");
        assert!(usd.signature_text.contains("EUR Currency = iota"));
        assert_eq!(usd.doc_markdown, "The supported currencies.");
        let module = symbol(&shard, "money");
        assert!(module.doc_markdown.contains("# Accounts"));
        assert!(!module.doc_markdown.contains("pkg.go.dev"));
        for symbol in &shard.symbols {
            let symbol_source = symbol.source.as_ref().expect("every symbol has a source");
            assert_eq!(symbol_source.file, SOURCE, "{}", symbol.id);
            assert!(symbol_source.line > 0);
            assert_eq!(
                extension(symbol, "go.config").unwrap(),
                Some("goos=linux;goarch=amd64;tags=;cgo=0;json=1")
            );
        }
        assert_eq!(
            extension(module, "go.excluded").unwrap(),
            Some("tools/docs/go/fixture/windows.go")
        );
    }

    #[test]
    fn build_constraints_follow_the_configured_goos() {
        let windows = shard("DX_FIXTURE_WINDOWS_SHARD").unwrap();
        let only = symbol(&windows, "WindowsOnly");
        assert_eq!(
            only.source.as_ref().map(|text| text.file.as_str()),
            Some("tools/docs/go/fixture/windows.go")
        );
        let module = symbol(&windows, "money");
        assert_eq!(extension(module, "go.excluded").unwrap(), Some(""));
        assert_eq!(
            extension(module, "go.config").unwrap(),
            Some("goos=windows;goarch=amd64;tags=;cgo=0;json=1")
        );
    }

    #[test]
    fn a_changed_doc_changes_the_shard_bytes() {
        let base = fs::read(dx_testing::env_file("DX_FIXTURE_SHARD")).expect("read");
        let changed = fs::read(dx_testing::env_file("DX_FIXTURE_CHANGED_SHARD")).expect("read");
        assert_ne!(base, changed);
        let changed_shard = decode_shard(&changed).expect("decodes");
        assert_eq!(
            symbol(&changed_shard, "Account.Deposit").doc_markdown,
            "Deposit adds an amount to the balance and never fails."
        );
    }

    fn run(var: &str, dir: &Path, args: &[&str]) -> (i32, String) {
        let output = Command::new(dx_testing::env_file(var))
            .args(args)
            .current_dir(dir)
            .run_output()
            .expect("run the tool");
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }

    #[test]
    fn the_driver_fails_on_a_broken_package_and_writes_nothing() {
        let dir_tmp = dx_test_scratch::tempdir("go-driver");
        let dir = dir_tmp.path().to_path_buf();
        fs::write(dir.join("broken.go"), "package broken\n\nfunc Broken( {\n").expect("write");
        fs::write(dir.join("srcs.tsv"), "broken.go\tpkg/broken.go\t0\n").expect("write");
        let (code, stderr) = run(
            "DX_GODOC_JSON",
            &dir,
            &[
                "--importpath",
                "example.com/broken",
                "--srcs-file",
                "srcs.tsv",
                "--out",
                "out.json",
            ],
        );
        assert_eq!(code, 1i32, "{stderr}");
        assert!(stderr.contains("cannot parse pkg/broken.go"), "{stderr}");
        assert!(!dir.join("out.json").exists());
    }

    #[test]
    fn the_converter_rejects_bad_json_and_writes_no_shard() {
        let dir_tmp = dx_test_scratch::tempdir("go-extract");
        let dir = dir_tmp.path().to_path_buf();
        let json =
            fs::read_to_string(dx_testing::env_file("DX_FIXTURE_JSON")).expect("driver json");
        assert!(json.contains("\"schema\": 1,"));
        fs::write(
            dir.join("new.json"),
            json.replace("\"schema\": 1,", "\"schema\": 9,"),
        )
        .expect("write");
        let (code, stderr) = run(
            "DX_GO_EXTRACT",
            &dir,
            &["go_extract", "--json", "new.json", "--out", "shard.ir.pb"],
        );
        assert_eq!(code, 1i32, "{stderr}");
        assert!(stderr.contains("schema 9 is not supported"), "{stderr}");
        assert!(!dir.join("shard.ir.pb").exists());
        fs::write(dir.join("ok.json"), &json).expect("write");
        let (ok_code, ok_stderr) = run(
            "DX_GO_EXTRACT",
            &dir,
            &["go_extract", "--json", "ok.json", "--out", "shard.ir.pb"],
        );
        assert_eq!(ok_code, 0i32, "{ok_stderr}");
        let written = fs::read(dir.join("shard.ir.pb")).expect("shard");
        assert_eq!(
            written,
            fs::read(dx_testing::env_file("DX_FIXTURE_SHARD")).expect("fixture")
        );
    }

    #[test]
    fn another_subcommand_is_a_usage_error() {
        let output = Command::new(dx_testing::env_file("DX_GO_EXTRACT"))
            .arg("other")
            .run_output()
            .expect("run go_extract");
        dx_testing::assert_exit_code(&output, 2);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "go_extract: the first argument must be go_extract\n"
        );
    }
}
