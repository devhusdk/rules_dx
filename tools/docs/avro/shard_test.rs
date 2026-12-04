<<<<<<< HEAD
//! Avro fixture shard checks.

use documentation_ir::proto::{DocIr, Symbol, SymbolKind};
use documentation_ir::validate_shard;
use dx_testing as _;
use shard_test_support::shard;

#[cfg(test)]
mod tests {
    use super::*;

    const PREFIX: &str = "avro:shop:";

=======
//! Avro docs shard tests.

#[cfg(test)]
mod tests {

    use documentation_ir::proto::{DocIr, Symbol, SymbolKind};
    use documentation_ir::validate_shard;
    use dx_testing as _;
    use shard_test_support::shard;

    const PREFIX: &str = "avro:shop:";

>>>>>>> origin/main
    fn symbol<'shard>(shard: &'shard DocIr, name: &str) -> &'shard Symbol {
        shard_test_support::symbol(shard, &format!("{PREFIX}{name}")).unwrap()
    }

    #[test]
    fn the_fixture_shard_documents_the_avsc_and_the_avdl() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(shard.language, "avro");
        assert_eq!(shard.package, "shop");
        for symbol in &shard.symbols {
<<<<<<< HEAD
            if symbol.kind != i32::from(SymbolKind::EnumVariant) {
=======
            if symbol.kind() != SymbolKind::EnumVariant {
>>>>>>> origin/main
                assert!(!symbol.doc_markdown.is_empty(), "{} has no doc", symbol.id);
            }
        }
        for (qualified, kind, doc, file) in [
            (
                "shop.v1.Order",
                SymbolKind::Class,
                "A customer order.",
                "tools/docs/avro/fixture/shop.avsc",
            ),
            (
                "shop.v1.Order.id",
                SymbolKind::Field,
                "The order id.",
                "tools/docs/avro/fixture/shop.avsc",
            ),
            (
                "shop.v1.Status",
                SymbolKind::Enum,
                "Where an order is in its life.",
                "tools/docs/avro/fixture/shop.avsc",
            ),
            (
                "shop.v1.Digest",
                SymbolKind::TypeAlias,
                "A 128 bit content hash.",
                "tools/docs/avro/fixture/shop.avsc",
            ),
            (
                "shop.v1.Line.sku",
                SymbolKind::Field,
                "What was bought.",
                "tools/docs/avro/fixture/service.avdl",
            ),
            (
                "shop.v1.NoSuchOrder",
                SymbolKind::Class,
                "Raised when an order id is unknown.",
                "tools/docs/avro/fixture/service.avdl",
            ),
        ] {
            let found = symbol(&shard, qualified);
<<<<<<< HEAD
            assert_eq!(found.kind, i32::from(kind), "{qualified}");
=======
            assert_eq!(found.kind(), kind, "{qualified}");
>>>>>>> origin/main
            assert_eq!(found.doc_markdown, doc, "{qualified}");
            let source = found.source.as_ref().expect("source");
            assert_eq!(source.file, file, "{qualified}");
            assert!(!source.generated, "{qualified}");
        }
        let status = symbol(&shard, "shop.v1.Order.status");
        assert_eq!(status.signature_text, "shop.v1.Status status");
    }
}
