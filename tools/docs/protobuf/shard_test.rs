//! Checks the protobuf documentation extractor against its fixture.

#[cfg(test)]
mod tests {
    use documentation_ir::proto::{DocIr, Symbol, SymbolKind};
    use documentation_ir::validate_shard;
    use dx_testing as _;
    use shard_test_support::shard;

    const PREFIX: &str = "protobuf:shop:";

    fn symbol<'shard>(shard: &'shard DocIr, name: &str) -> &'shard Symbol {
        shard_test_support::symbol(shard, &format!("{PREFIX}{name}")).unwrap()
    }

    #[test]
    fn the_fixture_shard_documents_every_item_with_its_comment() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(shard.language, "protobuf");
        assert_eq!(shard.package, "shop");
        for symbol in &shard.symbols {
            assert!(!symbol.doc_markdown.is_empty(), "{} has no doc", symbol.id);
        }
        for (qualified, kind, doc) in [
            (
                "tools.docs.protobuf.fixture.shop.v1.Order",
                SymbolKind::Class,
                "A customer order.",
            ),
            (
                "tools.docs.protobuf.fixture.shop.v1.Order.Line",
                SymbolKind::Class,
                "One line of an order.",
            ),
            (
                "tools.docs.protobuf.fixture.shop.v1.Order.id",
                SymbolKind::Field,
                "The order id.",
            ),
            (
                "tools.docs.protobuf.fixture.shop.v1.ShopService",
                SymbolKind::Interface,
                "The order API.",
            ),
            (
                "tools.docs.protobuf.fixture.shop.v1.ShopService.GetOrder",
                SymbolKind::Method,
                "Reads one order.",
            ),
        ] {
            let found = symbol(&shard, qualified);
            assert_eq!(found.kind, i32::from(kind), "{qualified}");
            assert_eq!(found.doc_markdown, doc, "{qualified}");
        }
        let map = symbol(&shard, "tools.docs.protobuf.fixture.shop.v1.Order.labels");
        assert_eq!(map.signature_text, "map<string, string> labels = 4;");
        assert!(
            !shard
                .symbols
                .iter()
                .any(|sym| sym.id.contains("LabelsEntry"))
        );
        let watch = symbol(
            &shard,
            "tools.docs.protobuf.fixture.shop.v1.ShopService.Watch",
        );
        assert_eq!(
            watch.signature_text,
            "rpc Watch(tools.docs.protobuf.fixture.shop.v1.WatchRequest) returns (stream tools.docs.protobuf.fixture.shop.v1.WatchResponse);"
        );
        let status = symbol(&shard, "tools.docs.protobuf.fixture.shop.v1.Order.status");
        assert_eq!(
            status.signature_text,
            "tools.docs.protobuf.fixture.shop.v1.Status status = 2;"
        );
    }

    #[test]
    fn the_imported_proto_is_not_documented_by_the_importing_shard() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        assert!(!shard.symbols.iter().any(|sym| sym.id.contains("Stamp")));
        let source = symbol(&shard, "tools.docs.protobuf.fixture.shop.v1.Order")
            .source
            .clone()
            .expect("source");
        assert_eq!(
            source.file,
            "tools/docs/protobuf/fixture/shop/v1/shop.proto"
        );
        assert_eq!(source.line, 8);
        assert!(!source.generated);
    }
}
