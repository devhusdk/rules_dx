use documentation_ir::proto::SymbolKind;

use super::*;

fn options(language: Language) -> Options {
    Options {
        generated: Vec::new(),
        language,
        out: "out.ir.pb".to_owned(),
        package: "shop".to_owned(),
        refs: Vec::new(),
        root: "api".to_owned(),
        schemas: Vec::new(),
    }
}

fn document(source: &str, text: &str) -> Document {
    Document {
        source: source.to_owned(),
        text: text.to_owned(),
    }
}

fn converted(language: Language, documents: &[Document], refs: &[Document]) -> DocIr {
    convert(documents, refs, &options(language)).unwrap()
}

fn read_one(language: Language, source: &str, text: &str) -> DocIr {
    converted(language, &[document(source, text)], &[])
}

fn error_of(language: Language, source: &str, text: &str) -> String {
    convert(&[document(source, text)], &[], &options(language))
        .unwrap_err()
        .to_string()
}

fn found<'shard>(shard: &'shard DocIr, name: &str) -> &'shard Symbol {
    shard
        .symbols
        .iter()
        .find(|symbol| symbol.display_name == name)
        .unwrap_or_else(|| {
            let names: Vec<&str> = shard
                .symbols
                .iter()
                .map(|symbol| symbol.display_name.as_str())
                .collect();
            panic!("no {name} in {names:?}")
        })
}

fn check(shard: &DocIr, rows: &[(&str, SymbolKind, &str, &str, u64)]) {
    for (name, kind, signature, doc, line) in rows {
        let symbol = found(shard, name);
        assert_eq!(symbol.kind(), *kind, "{name}");
        assert_eq!(symbol.signature_text, *signature, "{name}");
        assert_eq!(symbol.doc_markdown, *doc, "{name}");
        assert_eq!(symbol.source.as_ref().unwrap().line, *line, "{name}");
    }
}

fn params(symbol: &Symbol) -> Vec<(&str, &str, &str)> {
    symbol
        .params
        .iter()
        .map(|param| {
            (
                param.name.as_str(),
                param.r#type.as_str(),
                param.doc.as_str(),
            )
        })
        .collect()
}

#[test]
fn thrift_definitions_keep_their_docs_and_signatures() {
    let shard = read_one(
        Language::Thrift,
        "api/v1/shop.thrift",
        r#"include "base.thrift"
namespace * shop
namespace py.twisted shop.tx (wire = "a")

/**
 * The most lines
 * an order has.
 */
const i32 MAX = -10
const map<string, i32> SIZES = {"a": 1, 'b': 2};
# a plain comment
typedef list<base.Id> (cpp.template = "std::list") Ids

/** A choice. */
union Choice {
  1: i64 number (go.tag = "x");
  /* not a doc */
  2: binary raw
  optional map<string, list<i32>> deep = {"k": [1, 2]},
  -1: double rate = 1.5e-3,
} (final = "true")

service Orders extends base.Desk {
  oneway void ping(),
  /** Finds. */
  Order find(1: string id, /** How many. */ 2: i32 count = 3) throws (1: Gone gone) (deprecated = "yes");
}
"#,
    );
    check(
        &shard,
        &[
            (
                "v1/shop.MAX",
                SymbolKind::Constant,
                "const i32 MAX = -10",
                "The most lines\nan order has.",
                9,
            ),
            (
                "v1/shop.SIZES",
                SymbolKind::Constant,
                r#"const map<string, i32> SIZES = {"a": 1, 'b': 2}"#,
                "",
                10,
            ),
            (
                "v1/shop.Ids",
                SymbolKind::TypeAlias,
                r#"typedef list<base.Id> (cpp.template = "std::list") Ids"#,
                "",
                12,
            ),
            (
                "v1/shop.Choice",
                SymbolKind::Class,
                "union Choice",
                "A choice.",
                15,
            ),
            (
                "v1/shop.Choice.raw",
                SymbolKind::Field,
                "2: binary raw",
                "",
                18,
            ),
            (
                "v1/shop.Choice.deep",
                SymbolKind::Field,
                r#"optional map<string, list<i32>> deep = {"k": [1, 2]}"#,
                "",
                19,
            ),
            (
                "v1/shop.Choice.rate",
                SymbolKind::Field,
                "-1: double rate = 1.5e-3",
                "",
                20,
            ),
            (
                "v1/shop.Orders",
                SymbolKind::Interface,
                "service Orders extends base.Desk",
                "",
                23,
            ),
            (
                "v1/shop.Orders.ping",
                SymbolKind::Method,
                "oneway void ping()",
                "",
                24,
            ),
        ],
    );
    let find = found(&shard, "v1/shop.Orders.find");
    assert_eq!(find.doc_markdown, "Finds.");
    assert_eq!(
        params(find),
        [("id", "string", ""), ("count", "i32", "How many.")]
    );
    assert_eq!(find.returns.as_ref().unwrap().r#type, "Order");
}

#[test]
fn flatbuffers_ids_follow_the_namespace_in_effect() {
    let shard = read_one(
        Language::Flatbuffers,
        "api/shop.fbs",
        r#"include "base.fbs";
attribute "priority";
/// Outside.
struct Point { x: float; y: float = 1.0; }
namespace a.b;
// a plain comment
/// Two
/// lines.
union Any (bit_flags) { Point, other: a.b.Order, }
table Order (key: "x") {
  /// The names.
  names: [string] (required, priority: 1);
}
namespace ;
rpc_service Desk {
  /// Streams.
  Watch(a.b.Order): Point (streaming: "server");
}
root_type a.b.Order;
{ "x": 1.0 }
"#,
    );
    check(
        &shard,
        &[
            ("Point", SymbolKind::Class, "struct Point", "Outside.", 4),
            ("Point.y", SymbolKind::Field, "y: float = 1.0", "", 4),
            (
                "a.b.Any",
                SymbolKind::Enum,
                "union Any (bit_flags)",
                "Two\nlines.",
                9,
            ),
            (
                "a.b.Any.other",
                SymbolKind::EnumVariant,
                "other: a.b.Order",
                "",
                9,
            ),
            (
                "a.b.Order.names",
                SymbolKind::Field,
                "names: [string] (required, priority: 1)",
                "The names.",
                12,
            ),
            (
                "Desk.Watch",
                SymbolKind::Method,
                r#"Watch(a.b.Order): Point (streaming: "server")"#,
                "Streams.",
                17,
            ),
        ],
    );
    let watch = found(&shard, "Desk.Watch");
    assert_eq!(params(watch), [("request", "a.b.Order", "")]);
    assert_eq!(watch.returns.as_ref().unwrap().r#type, "Point");
}

#[test]
fn capnproto_docs_are_the_comments_right_after_a_declaration() {
    let shard = read_one(
        Language::Capnproto,
        "api/shop.capnp",
        r#"# The header is no doc.
@0xb3f1c9a27d5e4a10;
using Base = import "base.capnp";
$Base.namespace("shop");
const limit :UInt32 = 10;
# The most.
annotation note @0xabcdefabcdefabcd (struct) :Text;

struct Box(T) $note("a") {
  # Holds
  # one.

  # A stray comment.
  union {
    item @0 :T;
    # The thing.
    empty :group {
      why @1 :Text = "no; {thing}";
      # Its reason.
    }
  }
}
interface Desk extends(Base.Root, Other(Text)) {
  find @0 [T] (id :Text = "a,b", size :List(Int8)) -> (order :Order) $note("x");
  # Finds.
  stop @1 Request -> stream;
  drop @2 ();
}
"#,
    );
    check(
        &shard,
        &[
            (
                "shop.limit",
                SymbolKind::Constant,
                "const limit :UInt32 = 10",
                "The most.",
                5,
            ),
            (
                "shop.note",
                SymbolKind::Macro,
                "annotation note @0xabcdefabcdefabcd (struct) :Text",
                "",
                7,
            ),
            (
                "shop.Box",
                SymbolKind::Class,
                r#"struct Box(T) $note("a")"#,
                "Holds\none.",
                9,
            ),
            (
                "shop.Box.item",
                SymbolKind::Field,
                "item @0 :T",
                "The thing.",
                15,
            ),
            (
                "shop.Box.empty.why",
                SymbolKind::Field,
                r#"why @1 :Text = "no; {thing}""#,
                "Its reason.",
                18,
            ),
            (
                "shop.Desk",
                SymbolKind::Interface,
                "interface Desk extends(Base.Root, Other(Text))",
                "",
                23,
            ),
        ],
    );
    let find = found(&shard, "shop.Desk.find");
    assert_eq!(find.doc_markdown, "Finds.");
    assert_eq!(
        params(find),
        [("id", "Text", ""), ("size", "List(Int8)", "")]
    );
    assert_eq!(find.returns.as_ref().unwrap().r#type, "(order :Order)");
    let stop = found(&shard, "shop.Desk.stop");
    assert_eq!(params(stop), [("params", "Request", "")]);
    assert_eq!(stop.returns.as_ref().unwrap().r#type, "stream");
    let drop = found(&shard, "shop.Desk.drop");
    assert_eq!(drop.params, Vec::new());
    assert_eq!(drop.returns, None);
}

const PETS: &str = r##"openapi: 3.0.3
info: {title: Pets, version: 1.2.0}
paths:
  /pets/{petId}:
    parameters:
      - {name: petId, in: path, required: true, description: Which pet., schema: {type: string}}
      - {name: petId, in: query, schema: {type: string}}
    get:
      summary: Shows a pet.
      deprecated: true
      parameters:
        - {name: petId, in: path, required: true, description: Its own pet., schema: {type: integer, format: int64}}
      responses:
        default: {$ref: "../common.json#/responses/Failed"}
        200:
          description: The pet.
          content: {application/json: {schema: {$ref: "#/components/schemas/Pet"}}}
    x-note: none
  /files/{path}:
    $ref: ../common.json#/paths/~1files~1%7Bpath%7D
components:
  schemas:
    Animal:
      type: object
      properties:
        name: {type: string}
    Pet:
      allOf:
        - $ref: "#/components/schemas/Animal"
        - type: object
          required: [age]
          properties:
            age: {type: integer, default: 1, description: In years.}
            owner:
              type: object
              properties:
                email: {type: string, nullable: true}
            tags: {type: array, items: {type: string}}
    Size: {type: string, enum: [small, 2], title: How big.}
    Any: {oneOf: [{$ref: "#/components/schemas/Pet"}, {type: "null"}]}
    Counts: {type: object, additionalProperties: {type: integer}}
"##;

const COMMON: &str = r#"{
  "responses": {"Failed": {"description": "It failed."}},
  "paths": {"/files/{path}": {"put": {
    "operationId": "putFile",
    "requestBody": {"description": "The bytes.", "content": {"text/plain": {"schema": {"type": "string"}}}},
    "responses": {"204": {"description": "Stored."}}
  }}}
}"#;

#[test]
fn openapi_operations_follow_references_into_other_documents() {
    let shard = converted(
        Language::ApiSpec,
        &[document("api/v1/pets.yaml", PETS)],
        &[document("api/common.json", COMMON)],
    );
    let get = found(&shard, "GET /pets/{petId}");
    assert_eq!(get.kind(), SymbolKind::Function);
    assert_eq!(get.source.as_ref().unwrap().line, 8);
    assert_eq!(
        get.doc_markdown,
        "Deprecated.\n\nShows a pet.\n\nParameters:\n\n- `petId` (`path integer(int64)`): Its own pet.\n- `petId` (`query string, optional`)\n\nResponses:\n\n- `200` (`Pet`): The pet.\n- `default`: It failed."
    );
    assert_eq!(get.returns.as_ref().unwrap().r#type, "Pet");
    let put = found(&shard, "PUT /files/{path}");
    assert_eq!(put.signature_text, "putFile: PUT /files/{path}");
    assert_eq!(params(put), [("body", "string", "The bytes.")]);
}

#[test]
fn openapi_schemas_become_types_fields_and_variants() {
    let shard = converted(
        Language::ApiSpec,
        &[document("api/v1/pets.yaml", PETS)],
        &[document("api/common.json", COMMON)],
    );
    check(
        &shard,
        &[
            ("Pet", SymbolKind::Class, "object Pet: Animal", "", 27),
            (
                "Pet.age",
                SymbolKind::Field,
                "age: integer = 1",
                "In years.",
                33,
            ),
            (
                "Pet.owner.email",
                SymbolKind::Field,
                "email?: string | null",
                "",
                37,
            ),
            (
                "Pet.tags",
                SymbolKind::Field,
                "tags?: array<string>",
                "",
                38,
            ),
            (
                "Size",
                SymbolKind::Enum,
                "enum Size: string",
                "How big.",
                39,
            ),
            ("Size.2", SymbolKind::EnumVariant, "2", "", 39),
            (
                "Any",
                SymbolKind::TypeAlias,
                "type Any = Pet | null",
                "",
                40,
            ),
            (
                "Counts",
                SymbolKind::TypeAlias,
                "type Counts = map<string, integer>",
                "",
                41,
            ),
        ],
    );
    let age = found(&shard, "Pet.age");
    assert_eq!(
        age.relations.as_ref().unwrap().member_of,
        [found(&shard, "Pet").id.clone()]
    );
}

#[test]
fn swagger_and_webhooks_are_read_too() {
    let swagger = read_one(
        Language::ApiSpec,
        "api/old.json",
        r##"{
  "swagger": "2.0",
  "paths": {"/a": {"post": {"parameters": [{"name": "it", "in": "body", "schema": {"$ref": "#/definitions/It"}}],
    "responses": {"200": {"description": "Fine.", "schema": {"$ref": "#/definitions/It"}}}}}},
  "definitions": {"It": {"type": "object", "properties": {"a": {"type": "string"}}}}
}"##,
    );
    let post = found(&swagger, "POST /a");
    assert_eq!(params(post), [("it", "body It, optional", "")]);
    assert_eq!(post.returns.as_ref().unwrap().r#type, "It");
    assert_eq!(found(&swagger, "It").kind(), SymbolKind::Class);
    let webhooks = read_one(
        Language::ApiSpec,
        "api/hooks.yaml",
        "openapi: 3.1.0\nwebhooks:\n  sold:\n    post: {summary: A pet left.}\n",
    );
    assert_eq!(
        found(&webhooks, "webhook POST sold").doc_markdown,
        "A pet left."
    );
}

#[test]
fn asyncapi_two_channels_hold_their_actions() {
    let shard = read_one(
        Language::ApiSpec,
        "api/events.yaml",
        r##"asyncapi: 2.6.0
info: {title: Events, version: "1"}
channels:
  pets/{id}:
    description: Pet news.
    parameters:
      id: {description: Which pet.}
    publish:
      operationId: tell
      summary: Tells it.
      message:
        oneOf:
          - $ref: "#/components/messages/Sold"
          - {name: Moved}
components:
  messages:
    Sold:
      title: Sold.
      payload: {type: object, properties: {to: {type: string}}}
"##,
    );
    check(
        &shard,
        &[
            (
                "pets/{id}",
                SymbolKind::Interface,
                "channel pets/{id}",
                "Pet news.\n\nParameters:\n\n- `id`: Which pet.",
                4,
            ),
            (
                "pets/{id} publish",
                SymbolKind::Method,
                "tell: publish Sold | Moved",
                "Tells it.",
                8,
            ),
            (
                "Sold",
                SymbolKind::Class,
                "message Sold: object",
                "Sold.",
                17,
            ),
        ],
    );
    assert_eq!(found(&shard, "Sold.to").signature_text, "to?: string");
}

#[test]
fn a_broken_schema_is_named_with_the_reason() {
    for (language, source, text, expected) in [
        (
            Language::Thrift,
            "a.thrift",
            "struct A {\n  1: string\n}",
            "a.thrift: line 3: expected a name, found '}'",
        ),
        (
            Language::Thrift,
            "a.thrift",
            "\n/* open",
            "a.thrift: line 2: a string or comment has no end",
        ),
        (
            Language::Flatbuffers,
            "a.fbs",
            "table A {",
            "a.fbs: line 1: expected a name, found 'end of file'",
        ),
        (
            Language::Capnproto,
            "a.capnp",
            "struct A {}\n}",
            "a.capnp: line 2: expected a definition, found '}'",
        ),
        (
            Language::ApiSpec,
            "a.yaml",
            "info: {}",
            "a.yaml names no openapi, swagger or asyncapi version",
        ),
        (
            Language::ApiSpec,
            "a.yaml",
            "openapi: 3.1.0\npaths: {/a: {$ref: \"b.yaml#/c\"}}",
            "a.yaml: cannot resolve $ref 'b.yaml#/c'",
        ),
        (
            Language::ApiSpec,
            "a.yaml",
            "openapi: 3.1.0\npaths: {/a: {$ref: \"#/paths/~1a\"}}",
            "a.yaml: cannot resolve $ref '#/paths/~1a'",
        ),
    ] {
        assert_eq!(error_of(language, source, text), expected);
    }
}

#[test]
fn a_generated_schema_is_marked() {
    let shard = convert(
        &[
            document("api/a.fbs", "table A {}"),
            document("api/b.fbs", "table B {}"),
        ],
        &[],
        &Options {
            generated: vec!["api/b.fbs".to_owned()],
            ..options(Language::Flatbuffers)
        },
    )
    .unwrap();
    let generated = |name| found(&shard, name).source.as_ref().unwrap().generated;
    assert!(!generated("A"));
    assert!(generated("B"));
}

fn parsed(args: &[&str]) -> Result<Options, ArgsError> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    parse(&args)
}

#[test]
fn flags_name_the_language_and_the_inputs() {
    let base = ["--package", "shop", "--out", "o", "--language"];
    let with = |rest: &[&str]| parsed(&[&base, rest].concat());
    let options = with(&["thrift", "--schema", "x/a.thrift=a.thrift"]).unwrap();
    assert_eq!(options.language, Language::Thrift);
    assert_eq!(
        options.schemas,
        [Input {
            file: "x/a.thrift".to_owned(),
            source: "a.thrift".to_owned()
        }]
    );
    assert!(matches!(
        with(&["cobol"]),
        Err(ArgsError::UnknownLanguage(_))
    ));
    assert!(matches!(
        with(&["thrift", "--ref", "a.thrift"]),
        Err(ArgsError::NotPair { flag: "--ref", .. })
    ));
}

#[test]
fn an_invalid_package_is_refused() {
    let refused = convert(
        &[],
        &[],
        &Options {
            package: "a:b".to_owned(),
            ..options(Language::Thrift)
        },
    );
    assert!(matches!(refused, Err(ExtractError::InvalidPackage(_))));
}
