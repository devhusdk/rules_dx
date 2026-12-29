#[cfg(test)]
mod tests {
    use documentation_ir::proto::SymbolKind;
    use documentation_ir::{escape_segment, validate_shard};
    use shard_test_support::{shard, symbol};

    type Row = (
        &'static [&'static str],
        SymbolKind,
        &'static str,
        &'static str,
    );

    fn check(variable: &str, language: &str, file: &str, rows: &[Row]) {
        let shard = shard(variable).unwrap();
        validate_shard(&shard).unwrap();
        assert_eq!(shard.language, language);
        assert_eq!(shard.package, "shop");
        for (path, kind, signature, doc) in rows {
            let name = path
                .iter()
                .map(|segment| escape_segment(segment))
                .collect::<Vec<_>>()
                .join(".");
            let found = symbol(&shard, &format!("{language}:shop:{name}")).unwrap();
            assert_eq!(found.kind(), *kind, "{name}");
            assert_eq!(found.signature_text, *signature, "{name}");
            assert_eq!(found.doc_markdown, *doc, "{name}");
            let source = found.source.as_ref().unwrap();
            assert_eq!(source.file, format!("tools/docs/schema/fixture/{file}"));
            assert!(source.line > 0 && !source.generated, "{name}");
        }
    }

    #[test]
    fn a_thrift_library_documents_its_types_and_services() {
        check(
            "DX_SHARD_THRIFT",
            "thrift",
            "shop.thrift",
            &[
                (
                    &["shop", "Status"],
                    SymbolKind::Enum,
                    "enum Status",
                    "Where an order is in its life.",
                ),
                (
                    &["shop", "Order", "id"],
                    SymbolKind::Field,
                    "1: required string id",
                    "The order id.",
                ),
                (
                    &["shop", "Orders"],
                    SymbolKind::Interface,
                    "service Orders",
                    "The order desk.",
                ),
            ],
        );
    }

    #[test]
    fn a_flatbuffers_library_documents_its_tables_and_services() {
        check(
            "DX_SHARD_FLATBUFFERS",
            "flatbuffers",
            "shop.fbs",
            &[
                (
                    &["dx", "shop", "Order"],
                    SymbolKind::Class,
                    "table Order",
                    "A customer order.",
                ),
                (
                    &["dx", "shop", "Status", "Open"],
                    SymbolKind::EnumVariant,
                    "Open = 0",
                    "Not paid yet.",
                ),
                (
                    &["dx", "shop", "Orders", "Find"],
                    SymbolKind::Method,
                    "Find(Order): Order",
                    "Looks an order up.",
                ),
            ],
        );
    }

    #[test]
    fn a_capnproto_library_documents_its_structs_and_interfaces() {
        check(
            "DX_SHARD_CAPNPROTO",
            "capnproto",
            "shop.capnp",
            &[
                (
                    &["shop", "Order"],
                    SymbolKind::Class,
                    "struct Order",
                    "A customer order.",
                ),
                (
                    &["shop", "Order", "Status", "open"],
                    SymbolKind::EnumVariant,
                    "open @0",
                    "Not paid yet.",
                ),
                (
                    &["shop", "Orders", "find"],
                    SymbolKind::Method,
                    "find @0 (id :Text) -> (order :Order)",
                    "Looks an order up.",
                ),
            ],
        );
    }

    #[test]
    fn an_openapi_document_shows_its_operations_and_the_parameters_of_other_files() {
        check(
            "DX_SHARD_API_SPEC",
            "api_spec",
            "specs/shop.yaml",
            &[
                (
                    &["specs/shop"],
                    SymbolKind::Module,
                    "Shop 1.0.0 (openapi 3.1.0)",
                    "Shop\n\nOrders of the shop.",
                ),
                (
                    &["specs/shop", "GET /orders/{orderId}"],
                    SymbolKind::Function,
                    "findOrder: GET /orders/{orderId}",
                    "Looks an order up.\n\nParameters:\n\n- `orderId` (`path string`): Which order.\n\nResponses:\n\n- `200` (`Order`): The order.\n- `404`: No such order.",
                ),
                (
                    &["specs/shop", "Order", "id"],
                    SymbolKind::Field,
                    "id: string",
                    "The order id.",
                ),
            ],
        );
    }

    #[test]
    fn an_asyncapi_document_shows_its_channels_and_messages() {
        check(
            "DX_SHARD_API_SPEC",
            "api_spec",
            "specs/events.yaml",
            &[
                (
                    &["specs/events", "channel shipped"],
                    SymbolKind::Interface,
                    "channel orders.shipped",
                    "One message for each order that leaves.",
                ),
                (
                    &["specs/events", "operation announceShipped"],
                    SymbolKind::Function,
                    "send shipped: OrderShipped",
                    "Tells that an order left.",
                ),
                (
                    &["specs/events", "message OrderShipped", "id"],
                    SymbolKind::Field,
                    "id: string",
                    "The order id.",
                ),
            ],
        );
    }
}
