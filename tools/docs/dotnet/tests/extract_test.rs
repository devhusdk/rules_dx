#[cfg(test)]
mod tests {

    use documentation_ir::proto::{DocIr, Symbol, SymbolKind};
    use documentation_ir::validate_shard;
    use shard_test_support::shard;
    use std::fs;

    const PREFIX: &str = "csharp:Dx.Fixture.Ledger:Dx.Fixture.Ledger.";
    const ACCOUNT: &str = "tools/docs/dotnet/fixture/csharp/ledger/Account.cs";
    const ALIASES: &str = "tools/docs/dotnet/fixture/csharp/ledger/Aliases.cs";

    fn symbols<'shard>(shard: &'shard DocIr, name: &str) -> Vec<&'shard Symbol> {
        let id = format!("{PREFIX}{name}");
        let overload = format!("{id}~~");
        shard
            .symbols
            .iter()
            .filter(|sym| sym.id == id || sym.id.starts_with(&overload))
            .collect()
    }

    fn symbol<'shard>(shard: &'shard DocIr, name: &str) -> &'shard Symbol {
        let found = symbols(shard, name);
        assert_eq!(found.len(), 1, "{name} must name exactly one symbol");
        found[0]
    }

    fn overload<'shard>(shard: &'shard DocIr, name: &str, signature: &str) -> &'shard Symbol {
        symbols(shard, name)
            .into_iter()
            .find(|sym| sym.signature_text == signature)
            .unwrap_or_else(|| panic!("{name} has no overload {signature}"))
    }

    #[test]
    fn the_fixture_shard_maps_every_shape() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(shard.language, "csharp");
        assert_eq!(shard.package, "Dx.Fixture.Ledger");
        for (name, kind) in [
            ("Account", SymbolKind::Class),
            ("Account.Balance", SymbolKind::Property),
            ("Account.Changed", SymbolKind::Property),
            ("Account.ReadCurrency", SymbolKind::Method),
            ("Account.Larger~3CT~3E", SymbolKind::Method),
            ("AccountKind", SymbolKind::Enum),
            ("AccountKind.Savings", SymbolKind::EnumVariant),
            ("Entry", SymbolKind::Class),
            ("Entry.Cents", SymbolKind::Field),
            ("IAuditable", SymbolKind::Interface),
            ("Names", SymbolKind::Class),
        ] {
            assert_eq!(symbol(&shard, name).kind(), kind, "{name}");
        }
        assert_eq!(symbols(&shard, "Account.Deposit").len(), 2);
        let _plain = symbol(&shard, "Plain.X");
        let _point = symbol(&shard, "Point");
        let ids: Vec<&str> = shard.symbols.iter().map(|sym| sym.id.as_str()).collect();
        assert!(
            !ids.iter().any(|id| id.contains("Hidden")),
            "an internal type leaked: {ids:?}"
        );
        assert!(
            !ids.iter().any(|id| id.contains("Freeze")),
            "a conditional member leaked: {ids:?}"
        );
    }

    #[test]
    fn signatures_docs_and_sources_come_from_the_compile() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        let deposit = overload(
            &shard,
            "Account.Deposit",
            "public decimal Deposit(long cents)",
        );
        assert_eq!(
            deposit.doc_markdown.lines().next(),
            Some("Adds a whole number of cents to the balance.")
        );
        let source = deposit.source.as_ref().expect("a source");
        assert_eq!((source.file.as_str(), source.line), (ACCOUNT, 47));
        assert!(!source.generated);
        let larger = symbol(&shard, "Account.Larger~3CT~3E");
        assert_eq!(
            larger.signature_text,
            "public static T Larger<T>(T left, T right) where T : IComparable<T>"
        );
        let names = symbol(&shard, "Names.Find");
        assert_eq!(
            names.signature_text,
            "public static string? Find(string key)"
        );
        let audit = symbol(&shard, "Account.Audit");
        assert!(audit.doc_markdown.contains("Audits the instance."));
        let account = symbol(&shard, "Account");
        assert_eq!(account.signature_text, "public class Account : IAuditable");
        assert!(account.doc_markdown.contains("not thread safe"));
        assert_eq!(
            account.relations.as_ref().expect("relations").implements,
            vec![format!("{PREFIX}IAuditable")]
        );
    }

    #[test]
    fn a_nullable_library_keeps_its_annotations_and_lines() {
        let shard = shard("DX_FIXTURE_ALIASES_SHARD").unwrap();
        for (name, signature, line) in [
            ("Aliases.Find", "public static string? Find(string key)", 9),
            ("Aliases.Echo", "public static string Echo(string key)", 18),
            (
                "Aliases.Last",
                "public static string? Last(string? key)",
                28,
            ),
        ] {
            let found = symbol(&shard, name);
            assert_eq!(found.signature_text, signature);
            let source = found.source.as_ref().expect("a source");
            assert_eq!((source.file.as_str(), source.line), (ALIASES, line));
        }
    }

    #[test]
    fn the_defines_select_the_members() {
        let base = shard("DX_FIXTURE_SHARD").unwrap();
        let extra = shard("DX_FIXTURE_EXTRA_SHARD").unwrap();
        assert_eq!(symbols(&base, "Account.Freeze").len(), 0usize);
        assert_eq!(symbols(&extra, "Account.Freeze").len(), 1);
        assert_ne!(
            fs::read(dx_testing::env_file("DX_FIXTURE_SHARD")).expect("read"),
            fs::read(dx_testing::env_file("DX_FIXTURE_EXTRA_SHARD")).expect("read")
        );
    }

    #[test]
    fn a_package_built_for_an_older_framework_does_not_fail_the_docs() {
        let shard = shard("DX_FIXTURE_WIRE_SHARD").unwrap();
        assert!(
            shard
                .symbols
                .iter()
                .any(|sym| sym.signature_text == "public static ByteString Encode(string text)")
        );
    }
}
