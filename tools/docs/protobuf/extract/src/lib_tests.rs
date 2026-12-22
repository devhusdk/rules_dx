use super::*;
use prost_types::source_code_info::Location;
use prost_types::{EnumValueDescriptorProto, MethodDescriptorProto, SourceCodeInfo};

const PREFIX: &str = "protobuf:shop:";

fn location(path: &[i32], line: i32, comment: &str) -> Location {
    Location {
        path: path.to_vec(),
        span: vec![line, 0, 1],
        leading_comments: if comment.is_empty() {
            None
        } else {
            Some(comment.to_owned())
        },
        ..Location::default()
    }
}

fn field(name: &str, number: i32, ty: Type, type_name: &str) -> FieldDescriptorProto {
    FieldDescriptorProto {
        name: Some(name.to_owned()),
        number: Some(number),
        label: Some(i32::from(Label::Optional)),
        r#type: Some(i32::from(ty)),
        type_name: (!type_name.is_empty()).then(|| type_name.to_owned()),
        ..FieldDescriptorProto::default()
    }
}

fn status_enum() -> EnumDescriptorProto {
    EnumDescriptorProto {
        name: Some("Status".to_owned()),
        value: vec![
            EnumValueDescriptorProto {
                name: Some("STATUS_UNKNOWN".to_owned()),
                number: Some(0i32),
                ..EnumValueDescriptorProto::default()
            },
            EnumValueDescriptorProto {
                name: Some("STATUS_OPEN".to_owned()),
                number: Some(1i32),
                ..EnumValueDescriptorProto::default()
            },
        ],
        ..EnumDescriptorProto::default()
    }
}

fn service() -> ServiceDescriptorProto {
    ServiceDescriptorProto {
        name: Some("Shop".to_owned()),
        method: vec![
            MethodDescriptorProto {
                name: Some("Get".to_owned()),
                input_type: Some(".shop.v1.Order".to_owned()),
                output_type: Some(".shop.v1.Order".to_owned()),
                ..MethodDescriptorProto::default()
            },
            MethodDescriptorProto {
                name: Some("Watch".to_owned()),
                input_type: Some(".shop.v1.Order".to_owned()),
                output_type: Some(".shop.v1.Order".to_owned()),
                client_streaming: Some(true),
                server_streaming: Some(true),
                ..MethodDescriptorProto::default()
            },
        ],
        ..ServiceDescriptorProto::default()
    }
}

fn file() -> FileDescriptorProto {
    let mut tags = field("tags", 2i32, Type::String, "");
    tags.label = Some(i32::from(Label::Repeated));
    let attrs = FieldDescriptorProto {
        label: Some(i32::from(Label::Repeated)),
        ..field("attrs", 3i32, Type::Message, ".shop.v1.Order.AttrsEntry")
    };
    let entry = DescriptorProto {
        name: Some("AttrsEntry".to_owned()),
        field: vec![
            field("key", 1i32, Type::String, ""),
            field("value", 2i32, Type::Int32, ""),
        ],
        options: Some(MessageOptions {
            map_entry: Some(true),
            ..MessageOptions::default()
        }),
        ..DescriptorProto::default()
    };
    let order = DescriptorProto {
        name: Some("Order".to_owned()),
        field: vec![
            field("id", 1i32, Type::String, ""),
            tags,
            attrs,
            field("status", 4i32, Type::Enum, ".shop.v1.Status"),
        ],
        nested_type: vec![
            entry,
            DescriptorProto {
                name: Some("Line".to_owned()),
                ..DescriptorProto::default()
            },
        ],
        enum_type: vec![EnumDescriptorProto {
            name: Some("Kind".to_owned()),
            value: vec![EnumValueDescriptorProto {
                name: Some("KIND_A".to_owned()),
                number: Some(0i32),
                ..EnumValueDescriptorProto::default()
            }],
            ..EnumDescriptorProto::default()
        }],
        ..DescriptorProto::default()
    };
    FileDescriptorProto {
        name: Some("shop/v1/shop.proto".to_owned()),
        package: Some("shop.v1".to_owned()),
        message_type: vec![order],
        enum_type: vec![status_enum()],
        service: vec![service()],
        source_code_info: Some(SourceCodeInfo {
            location: vec![
                location(&[4, 0], 5, " An order.\n\n Second paragraph.\n"),
                location(&[4, 0, 2, 0], 6, " The order id.\n"),
                location(&[4, 0, 2, 2], 8, " Free-form attributes.\n"),
                location(&[4, 0, 3, 1], 12, " One line of an order.\n"),
                location(&[4, 0, 4, 0], 14, " Order kinds.\n"),
                location(&[4, 0, 4, 0, 2, 0], 15, " First kind.\n"),
                location(&[5, 0], 20, " Order status.\n"),
                location(&[5, 0, 2, 1], 22, " The order is open.\n"),
                location(&[6, 0], 26, " The shop API.\n"),
                location(&[6, 0, 2, 0], 27, " Reads one order.\n"),
                location(&[6, 0, 2, 1], 29, " Streams orders.\n"),
            ],
        }),
        ..FileDescriptorProto::default()
    }
}

fn options() -> Options {
    let mut options = Options {
        descriptor: "in".to_owned(),
        out: "out".to_owned(),
        package: "shop".to_owned(),
        ..Options::default()
    };
    drop(options.srcs.insert(
        "shop/v1/shop.proto".to_owned(),
        "api/shop/v1/shop.proto".to_owned(),
    ));
    options
}

fn encode(files: Vec<FileDescriptorProto>) -> Vec<u8> {
    FileDescriptorSet { file: files }.encode_to_vec()
}

fn convert_one() -> DocIr {
    convert(&encode(vec![file()]), &options()).unwrap()
}

fn symbol<'shard>(shard: &'shard DocIr, qualified: &str) -> &'shard Symbol {
    let id = format!("{PREFIX}{qualified}");
    shard
        .symbols
        .iter()
        .find(|candidate| candidate.id == id)
        .unwrap_or_else(|| panic!("{id} is missing: {:?}", ids(shard)))
}

fn ids(shard: &DocIr) -> Vec<&str> {
    shard.symbols.iter().map(|item| item.id.as_str()).collect()
}

fn members(symbol: &Symbol) -> Vec<&str> {
    symbol
        .relations
        .as_ref()
        .map(|relations| relations.member_of.iter().map(String::as_str).collect())
        .unwrap_or_default()
}

#[test]
fn every_kind_maps_with_its_comment_and_line() {
    let shard = convert_one();
    let order = symbol(&shard, "shop.v1.Order");
    assert_eq!(order.kind, i32::from(SymbolKind::Class));
    assert_eq!(order.doc_markdown, "An order.\n\nSecond paragraph.");
    assert_eq!(order.signature_text, "message Order");
    let source = order.source.as_ref().unwrap();
    assert_eq!(source.file, "api/shop/v1/shop.proto");
    assert_eq!(source.line, 6);
    assert!(!source.generated);
    assert_eq!(members(order), Vec::<&str>::new());

    let id = symbol(&shard, "shop.v1.Order.id");
    assert_eq!(id.kind, i32::from(SymbolKind::Field));
    assert_eq!(id.signature_text, "string id = 1;");
    assert_eq!(id.doc_markdown, "The order id.");
    assert_eq!(members(id), vec![format!("{PREFIX}shop.v1.Order")]);

    let tags = symbol(&shard, "shop.v1.Order.tags");
    assert_eq!(tags.signature_text, "repeated string tags = 2;");

    let status = symbol(&shard, "shop.v1.Status");
    assert_eq!(status.kind, i32::from(SymbolKind::Enum));
    let open = symbol(&shard, "shop.v1.Status.STATUS_OPEN");
    assert_eq!(open.kind, i32::from(SymbolKind::EnumVariant));
    assert_eq!(open.signature_text, "STATUS_OPEN = 1;");
    assert_eq!(open.doc_markdown, "The order is open.");
    assert_eq!(members(open), vec![format!("{PREFIX}shop.v1.Status")]);

    let service = symbol(&shard, "shop.v1.Shop");
    assert_eq!(service.kind, i32::from(SymbolKind::Interface));
    let get = symbol(&shard, "shop.v1.Shop.Get");
    assert_eq!(get.kind, i32::from(SymbolKind::Method));
    assert_eq!(
        get.signature_text,
        "rpc Get(shop.v1.Order) returns (shop.v1.Order);"
    );
    assert_eq!(get.doc_markdown, "Reads one order.");
    assert_eq!(get.params[0].r#type, "shop.v1.Order");
}

#[test]
fn nested_types_and_enums_are_members_of_their_message() {
    let shard = convert_one();
    let line = symbol(&shard, "shop.v1.Order.Line");
    assert_eq!(line.kind, i32::from(SymbolKind::Class));
    assert_eq!(line.doc_markdown, "One line of an order.");
    assert_eq!(members(line), vec![format!("{PREFIX}shop.v1.Order")]);
    let kind = symbol(&shard, "shop.v1.Order.Kind");
    assert_eq!(kind.kind, i32::from(SymbolKind::Enum));
    assert_eq!(members(kind), vec![format!("{PREFIX}shop.v1.Order")]);
    let value = symbol(&shard, "shop.v1.Order.Kind.KIND_A");
    assert_eq!(value.doc_markdown, "First kind.");
    assert_eq!(members(value), vec![format!("{PREFIX}shop.v1.Order.Kind")]);
}

#[test]
fn map_fields_show_as_maps_and_entry_messages_are_hidden() {
    let shard = convert_one();
    let attrs = symbol(&shard, "shop.v1.Order.attrs");
    assert_eq!(attrs.signature_text, "map<string, int32> attrs = 3;");
    assert_eq!(attrs.doc_markdown, "Free-form attributes.");
    assert!(!ids(&shard).iter().any(|id| id.contains("AttrsEntry")));
}

#[test]
fn streaming_rpcs_are_marked() {
    let shard = convert_one();
    let watch = symbol(&shard, "shop.v1.Shop.Watch");
    assert_eq!(
        watch.signature_text,
        "rpc Watch(stream shop.v1.Order) returns (stream shop.v1.Order);"
    );
    assert_eq!(
        watch.returns.as_ref().unwrap().r#type,
        "stream shop.v1.Order"
    );
}

#[test]
fn missing_comments_are_flagged_incomplete_not_invented() {
    let shard = convert_one();
    let status_field = symbol(&shard, "shop.v1.Order.status");
    assert_eq!(status_field.doc_markdown, "");
    assert_eq!(status_field.extensions[0].key, KEY_INCOMPLETE);
    assert!(
        !symbol(&shard, "shop.v1.Order")
            .extensions
            .iter()
            .any(|extension| extension.key == KEY_INCOMPLETE)
    );
}

#[test]
fn a_descriptor_without_source_info_is_rejected() {
    let mut bare = file();
    bare.source_code_info = None;
    let error = convert(&encode(vec![bare]), &options()).unwrap_err();
    assert!(
        matches!(&error, ProtobufExtractError::NoSourceInfo { file } if file == "shop/v1/shop.proto")
    );
    assert_eq!(
        error.to_string(),
        "shop/v1/shop.proto has no source info; run protoc with --include_source_info"
    );
}

#[test]
fn a_file_outside_the_sources_is_rejected() {
    let mut other = options();
    other.srcs.clear();
    drop(
        other
            .srcs
            .insert("x.proto".to_owned(), "x.proto".to_owned()),
    );
    let error = convert(&encode(vec![file()]), &other).unwrap_err();
    assert!(
        matches!(&error, ProtobufExtractError::NotASource { file } if file == "shop/v1/shop.proto")
    );
    assert_eq!(
        error.to_string(),
        "descriptor set holds 'shop/v1/shop.proto', which is not one of the library's sources"
    );
}

#[test]
fn trailing_comments_document_an_item_without_a_leading_one() {
    let mut trailing = file();
    let info = trailing.source_code_info.as_mut().unwrap();
    info.location.push(Location {
        path: vec![4i32, 0i32, 2i32, 3i32],
        span: vec![9i32, 0i32, 1i32],
        trailing_comments: Some(" The status.\n".to_owned()),
        ..Location::default()
    });
    let shard = convert(&encode(vec![trailing]), &options()).unwrap();
    assert_eq!(
        symbol(&shard, "shop.v1.Order.status").doc_markdown,
        "The status."
    );
}

#[test]
fn symbols_are_sorted_and_the_shard_validates() {
    let shard = convert_one();
    let mut sorted = ids(&shard);
    sorted.sort_unstable();
    assert_eq!(ids(&shard), sorted);
    documentation_ir::validate_shard(&shard).unwrap();
}

#[test]
fn generated_sources_are_marked() {
    let mut generated = options();
    assert!(generated.generated.insert("shop/v1/shop.proto".to_owned()));
    let shard = convert(&encode(vec![file()]), &generated).unwrap();
    assert!(
        symbol(&shard, "shop.v1.Order")
            .source
            .as_ref()
            .unwrap()
            .generated
    );
}

#[test]
fn parse_collects_sources_and_rejects_a_src_without_a_path() {
    let args = |list: &[&str]| {
        list.iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    let parsed = parse(&args(&[
        "--descriptor",
        "d",
        "--package",
        "p",
        "--out",
        "o",
        "--src",
        "a.proto=x/a.proto",
        "--generated",
        "a.proto",
    ]))
    .unwrap();
    assert_eq!(parsed.srcs["a.proto"], "x/a.proto");
    assert!(parsed.generated.contains("a.proto"));
    let required = ["--descriptor", "d", "--package", "p", "--out", "o"];
    let with = |extra: &[&str]| args(&[&required[..], extra].concat());
    let no_path = parse(&with(&["--src", "nopath"])).unwrap_err();
    assert!(matches!(&no_path, ArgsError::NotPair { value } if value == "nopath"));
    assert_eq!(no_path.to_string(), "--src 'nopath' is not PROTO=PATH");
    let twice = parse(&with(&["--src", "a.proto=x", "--src", "a.proto=y"])).unwrap_err();
    assert!(matches!(&twice, ArgsError::RepeatedSrc { name } if name == "a.proto"));
    assert_eq!(twice.to_string(), "--src given twice for 'a.proto'");
}

#[test]
fn run_reports_an_unreadable_input() {
    let options = Options {
        descriptor: "/nonexistent/descriptor.pb".to_owned(),
        out: "out".to_owned(),
        package: "shop".to_owned(),
        ..Options::default()
    };
    let error = run(&options).unwrap_err();
    assert!(matches!(error, ProtobufExtractError::Read(_)));
    assert!(
        error
            .to_string()
            .starts_with("cannot read /nonexistent/descriptor.pb: "),
        "{error}"
    );
}
