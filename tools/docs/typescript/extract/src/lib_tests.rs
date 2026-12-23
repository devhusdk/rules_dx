use super::*;
use crate::types::render_type;
use documentation_ir::proto::DocIr;
use serde_json::{Value, json};
use std::fs;

fn settings() -> Settings {
    Settings {
        config: "tsconfig.json".to_owned(),
        package: "geo".to_owned(),
        source_prefix: "lib".to_owned(),
    }
}

fn project(children: &Value) -> String {
    json!({"schemaVersion": "2.0", "variant": "project", "kind": 1_i32, "name": "geo", "children": children}).to_string()
}

fn source(file: &str, line: u64) -> Value {
    json!([{"fileName": file, "line": line, "character": 1_i32}])
}

fn number() -> Value {
    json!({"type": "intrinsic", "name": "number"})
}

fn scale() -> Value {
    json!({
        "id": 1_i32, "name": "scale", "variant": "declaration", "kind": 64_i32, "flags": {},
        "sources": source("src/a.ts", 3),
        "signatures": [{
            "id": 2_i32, "name": "scale", "variant": "signature", "kind": 4096_i32, "flags": {},
            "comment": {
                "summary": [{"kind": "text", "text": "Multiplies "}, {"kind": "inline-tag", "tag": "@link", "text": "x"}],
                "blockTags": [
                    {"tag": "@returns", "content": [{"kind": "text", "text": "The product."}]},
                    {"tag": "@example", "content": [{"kind": "code", "text": "```ts\nscale(1)\n```"}]},
                    {"tag": "@deprecated", "content": [{"kind": "text", "text": "Use grow."}]}
                ]
            },
            "parameters": [{
                "id": 3_i32, "name": "by", "variant": "param", "kind": 32768_i32,
                "flags": {"isOptional": true},
                "comment": {"summary": [{"kind": "text", "text": "The factor."}]},
                "type": number(), "defaultValue": "2"
            }],
            "type": number()
        }]
    })
}

fn unit_alias() -> Value {
    json!({
        "id": 4_i32, "name": "Unit", "variant": "declaration", "kind": 2_097_152_i32, "flags": {},
        "sources": source("src/a.ts", 1),
        "children": [{
            "id": 5_i32, "name": "x", "variant": "declaration", "kind": 1024_i32, "flags": {},
            "sources": source("src/a.ts", 1), "type": number()
        }]
    })
}

fn convert_ok(children: &Value) -> DocIr {
    convert(&project(children), &settings()).expect("a valid project converts")
}

#[test]
fn a_function_becomes_a_symbol_with_signature_docs_and_source() {
    let shard = convert_ok(&json!([scale()]));
    assert_eq!(shard.language, "typescript");
    assert_eq!(shard.package, "geo");
    let symbol = &shard.symbols[0];
    assert_eq!(symbol.id, "typescript:geo:scale");
    assert_eq!(
        symbol.signature_text,
        "function scale(by: number = 2): number"
    );
    assert_eq!(
        symbol.doc_markdown,
        "Multiplies `x`\n\n**Deprecated:** Use grow."
    );
    assert_eq!(symbol.params[0].name, "by");
    assert_eq!(symbol.params[0].doc, "The factor.");
    assert_eq!(
        symbol.returns.as_ref().expect("returns").doc,
        "The product."
    );
    assert_eq!(symbol.examples, vec!["```ts\nscale(1)\n```".to_owned()]);
    let source = symbol.source.as_ref().expect("a source");
    assert_eq!((source.file.as_str(), source.line), ("lib/src/a.ts", 3));
    assert_eq!(symbol.extensions[0].key, "typescript.config");
    assert_eq!(symbol.extensions[0].value, b"tsconfig.json");
}

#[test]
fn symbols_are_sorted_and_aliases_expose_their_members() {
    let shard = convert_ok(&json!([scale(), unit_alias()]));
    let ids: Vec<&str> = shard
        .symbols
        .iter()
        .map(|text_value| text_value.id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            "typescript:geo:Unit",
            "typescript:geo:Unit.x",
            "typescript:geo:scale"
        ]
    );
    assert_eq!(shard.symbols[0].signature_text, "type Unit = { x: number }");
    let member = &shard.symbols[1];
    assert_eq!(
        member.relations.as_ref().expect("relations").member_of,
        vec!["typescript:geo:Unit".to_owned()]
    );
}

#[test]
fn overloads_get_numbered_ids() {
    let mut first = scale();
    let second = first["signatures"][0].clone();
    first["signatures"]
        .as_array_mut()
        .expect("signatures")
        .push(second);
    let shard = convert_ok(&json!([first]));
    let ids: Vec<&str> = shard
        .symbols
        .iter()
        .map(|text_value| text_value.id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec!["typescript:geo:scale#1", "typescript:geo:scale#2"]
    );
}

#[test]
fn private_members_are_not_documented() {
    let mut class = json!({
        "id": 9_i32, "name": "Box", "variant": "declaration", "kind": 128_i32, "flags": {},
        "sources": source("src/b.ts", 1),
        "children": [
            {"id": 10_i32, "name": "hidden", "variant": "declaration", "kind": 1024_i32,
             "flags": {"isPrivate": true}, "type": number()},
            {"id": 11_i32, "name": "open", "variant": "declaration", "kind": 1024_i32,
             "flags": {"isReadonly": true}, "sources": source("src/b.ts", 2), "type": number()}
        ],
        "implementedTypes": [{"type": "reference", "name": "Shape"}]
    });
    class["extendedTypes"] =
        json!([{"type": "reference", "name": "Base", "typeArguments": [number()]}]);
    let shard = convert_ok(&json!([class]));
    let ids: Vec<&str> = shard
        .symbols
        .iter()
        .map(|text_value| text_value.id.as_str())
        .collect();
    assert_eq!(ids, vec!["typescript:geo:Box", "typescript:geo:Box.open"]);
    assert_eq!(
        shard.symbols[0].signature_text,
        "class Box extends Base<number> implements Shape"
    );
    assert_eq!(shard.symbols[1].signature_text, "readonly open: number");
}

#[test]
fn a_re_export_points_at_its_target() {
    let alias = json!({
        "id": 20_i32, "name": "resize", "variant": "declaration", "kind": 4_194_304_i32,
        "flags": {}, "target": 1_i32, "sources": source("src/index.ts", 1)
    });
    let shard = convert_ok(&json!([scale(), alias]));
    assert!(
        shard
            .symbols
            .iter()
            .all(|text_value| text_value.id != "typescript:geo:resize"),
        "the alias has no symbol of its own; the site renders its page"
    );
    let target = shard
        .symbols
        .iter()
        .find(|text_value| text_value.id == "typescript:geo:scale")
        .expect("the target symbol");
    assert_eq!(
        target
            .relations
            .as_ref()
            .map(|reader| reader.reexported_as.clone()),
        Some(vec!["typescript:geo:resize".to_owned()])
    );
}

#[test]
fn a_dangling_re_export_is_an_error() {
    let alias = json!({
        "id": 20_i32, "name": "resize", "variant": "declaration", "kind": 4_194_304_i32,
        "flags": {}, "target": 99_i32
    });
    let error = convert(&project(&json!([alias])), &settings()).expect_err("no target");
    let TypescriptExtractError::UnresolvedReexport { alias: ref name } = error else {
        panic!("{error:?}");
    };
    assert_eq!(name, "resize");
}

#[test]
fn a_value_and_a_type_with_one_name_get_distinct_ids() {
    let value = json!({
        "id": 30_i32, "name": "Color", "variant": "declaration", "kind": 32_i32,
        "flags": {"isConst": true}, "type": number(),
        "sources": source("src/c.ts", 1)
    });
    let alias = json!({
        "id": 31_i32, "name": "Color", "variant": "declaration", "kind": 2_097_152_i32,
        "flags": {}, "type": number(), "sources": source("src/c.ts", 2)
    });
    let shard = convert_ok(&json!([value, alias]));
    let ids: Vec<&str> = shard
        .symbols
        .iter()
        .map(|text_value| text_value.id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec!["typescript:geo:Color", "typescript:geo:Color#type"]
    );
}

#[test]
fn a_namespace_merged_with_a_value_gets_a_distinct_id() {
    let class = json!({
        "id": 40_i32, "name": "Canvas", "variant": "declaration", "kind": 128_i32, "flags": {},
        "sources": source("src/d.ts", 1),
        "children": [{
            "id": 41_i32, "name": "width", "variant": "declaration", "kind": 1024_i32, "flags": {},
            "sources": source("src/d.ts", 2), "type": number()
        }]
    });
    let namespace = json!({
        "id": 42_i32, "name": "Canvas", "variant": "declaration", "kind": 4_i32, "flags": {},
        "sources": source("src/d.ts", 4),
        "children": [{
            "id": 43_i32, "name": "Options", "variant": "declaration", "kind": 2_097_152_i32,
            "flags": {}, "type": number(), "sources": source("src/d.ts", 5)
        }]
    });
    let shard = convert_ok(&json!([class, namespace]));
    let ids: Vec<&str> = shard
        .symbols
        .iter()
        .map(|text_value| text_value.id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            "typescript:geo:Canvas",
            "typescript:geo:Canvas#namespace",
            "typescript:geo:Canvas#namespace.Options",
            "typescript:geo:Canvas.width",
        ]
    );
    let options = &shard.symbols[2];
    assert_eq!(
        options
            .relations
            .as_ref()
            .map(|reader| reader.member_of.clone()),
        Some(vec!["typescript:geo:Canvas#namespace".to_owned()])
    );
}

#[test]
fn a_namespace_merged_with_a_function_gets_a_distinct_id() {
    let namespace = json!({
        "id": 44_i32, "name": "scale", "variant": "declaration", "kind": 4_i32, "flags": {},
        "sources": source("src/a.ts", 6),
        "children": [{
            "id": 45_i32, "name": "step", "variant": "declaration", "kind": 32_i32,
            "flags": {"isConst": true}, "type": number(), "sources": source("src/a.ts", 7)
        }]
    });
    let shard = convert_ok(&json!([namespace, scale()]));
    let ids: Vec<&str> = shard
        .symbols
        .iter()
        .map(|text_value| text_value.id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            "typescript:geo:scale",
            "typescript:geo:scale#namespace",
            "typescript:geo:scale#namespace.step",
        ]
    );
}

#[test]
fn a_re_export_of_overloads_points_at_the_first_overload() {
    let mut overloaded = scale();
    let second = overloaded["signatures"][0].clone();
    overloaded["signatures"]
        .as_array_mut()
        .expect("signatures")
        .push(second);
    let alias = json!({
        "id": 20_i32, "name": "resize", "variant": "declaration", "kind": 4_194_304_i32,
        "flags": {}, "target": 1_i32, "sources": source("src/index.ts", 1)
    });
    let shard = convert_ok(&json!([overloaded, alias]));
    let first = shard
        .symbols
        .iter()
        .find(|text_value| text_value.id == "typescript:geo:scale#1")
        .expect("the first overload");
    assert_eq!(
        first
            .relations
            .as_ref()
            .map(|reader| reader.reexported_as.clone()),
        Some(vec!["typescript:geo:resize".to_owned()])
    );
}

#[test]
fn interface_call_and_index_signatures_are_rendered() {
    let interface = json!({
        "id": 40_i32, "name": "Fn", "variant": "declaration", "kind": 256_i32, "flags": {},
        "sources": source("src/c.ts", 3),
        "signatures": [{
            "id": 41_i32, "name": "Fn", "variant": "signature", "kind": 16384_i32, "flags": {},
            "parameters": [{
                "id": 42_i32, "name": "x", "variant": "param", "kind": 32768_i32, "flags": {},
                "type": number()
            }],
            "type": {"type": "intrinsic", "name": "string"}
        }],
        "indexSignatures": [{
            "id": 43_i32, "name": "__index", "variant": "signature", "kind": 8192_i32, "flags": {},
            "parameters": [{
                "id": 44_i32, "name": "key", "variant": "param", "kind": 32768_i32, "flags": {},
                "type": {"type": "intrinsic", "name": "string"}
            }],
            "type": {"type": "intrinsic", "name": "unknown"}
        }]
    });
    let shard = convert_ok(&json!([interface]));
    assert_eq!(
        shard.symbols[0].signature_text,
        "interface Fn {\n  Fn(x: number): string;\n  [key: string]: unknown;\n}"
    );
}

#[test]
fn a_wrong_or_missing_schema_version_fails() {
    let mut document: Value = serde_json::from_str(&project(&json!([scale()]))).expect("json");
    document["schemaVersion"] = json!("3.0");
    for found in ["3.0", "1.0"] {
        document["schemaVersion"] = json!(found);
        let error = convert(&document.to_string(), &settings()).expect_err(found);
        assert!(
            matches!(error, TypescriptExtractError::UnsupportedSchema { .. }),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!("TypeDoc JSON schemaVersion '{found}' is not supported, expected '2.0'")
        );
    }
    document["schemaVersion"] = json!("2.0");
    let _unused1 = convert(&document.to_string(), &settings()).expect("2.0 is supported");
    let _unused2 = document
        .as_object_mut()
        .expect("object")
        .remove("schemaVersion");
    let missing_version = convert(&document.to_string(), &settings()).expect_err("no version");
    assert!(
        matches!(missing_version, TypescriptExtractError::NoSchemaVersion),
        "{missing_version:?}"
    );
}

#[test]
fn malformed_and_empty_extractions_fail() {
    type Case = (String, fn(&TypescriptExtractError) -> bool);
    let cases: [Case; 3] = [
        ("{not json".to_owned(), |error| {
            matches!(*error, TypescriptExtractError::Malformed(_))
        }),
        ("{\"variant\": \"declaration\"}".to_owned(), |error| {
            matches!(*error, TypescriptExtractError::NotProject)
        }),
        (project(&json!([])), |error| {
            matches!(*error, TypescriptExtractError::NoPublicApi)
        }),
    ];
    for (json, is_expected) in cases {
        let error = convert(&json, &settings()).expect_err(&json);
        assert!(is_expected(&error), "{error:?}");
    }
}

#[test]
fn unsupported_kinds_and_unsafe_sources_fail() {
    let odd =
        json!({"id": 1_i32, "name": "x", "variant": "declaration", "kind": 8192_i32, "flags": {}});
    let unsupported = convert(&project(&json!([odd])), &settings()).expect_err("unsupported kind");
    assert!(
        matches!(
            unsupported,
            TypescriptExtractError::UnsupportedReflectionKind { kind: 8192, .. }
        ),
        "{unsupported:?}"
    );
    let mut escaping = scale();
    escaping["signatures"][0]["sources"] = source("../outside.ts", 1);
    let escaping_error =
        convert(&project(&json!([escaping])), &settings()).expect_err("escaping source");
    assert!(
        matches!(escaping_error, TypescriptExtractError::InvalidIr(_)),
        "{escaping_error:?}"
    );
}

#[test]
fn duplicate_ids_fail() {
    let error = convert(&project(&json!([scale(), scale()])), &settings()).expect_err("duplicate");
    assert!(
        matches!(error, TypescriptExtractError::InvalidIr(_)),
        "{error:?}"
    );
}

fn rendered(ty: &Value) -> String {
    render_type(ty).expect("a supported type renders")
}

#[test]
fn types_render_with_the_parentheses_typescript_needs() {
    let string = json!({"type": "intrinsic", "name": "string"});
    let union = json!({"type": "union", "types": [number(), string]});
    assert_eq!(rendered(&union), "number | string");
    assert_eq!(
        rendered(&json!({"type": "array", "elementType": union})),
        "(number | string)[]"
    );
    assert_eq!(
        rendered(
            &json!({"type": "typeOperator", "operator": "readonly", "target": {"type": "array", "elementType": number()}})
        ),
        "readonly number[]"
    );
    assert_eq!(
        rendered(
            &json!({"type": "tuple", "elements": [number(), {"type": "namedTupleMember", "name": "s", "isOptional": true, "element": string}]})
        ),
        "[number, s?: string]"
    );
    assert_eq!(
        rendered(&json!({"type": "literal", "value": "cm"})),
        "\"cm\""
    );
    assert_eq!(rendered(&json!({"type": "literal", "value": 3_i32})), "3");
    assert_eq!(rendered(&json!({"type": "literal", "value": null})), "null");
    assert_eq!(
        rendered(&json!({"type": "literal", "value": {"value": "12", "negative": true}})),
        "-12n"
    );
    assert_eq!(
        rendered(
            &json!({"type": "reference", "name": "Color", "qualifiedName": "Property.Color", "package": "csstype"})
        ),
        "Property.Color"
    );
    assert_eq!(
        rendered(&json!({"type": "reference", "name": "Map", "typeArguments": [number(), string]})),
        "Map<number, string>"
    );
}

#[test]
fn function_and_object_types_render() {
    let function = json!({"type": "reflection", "declaration": {"signatures": [{
        "name": "__type", "parameters": [{"name": "n", "type": number(), "flags": {}}], "type": number()
    }]}});
    assert_eq!(rendered(&function), "(n: number) => number");
    assert_eq!(
        rendered(&json!({"type": "array", "elementType": function})),
        "((n: number) => number)[]"
    );
    let object = json!({"type": "reflection", "declaration": {"children": [
        {"name": "a", "flags": {"isOptional": true}, "type": number()}
    ], "indexSignatures": [{"parameters": [{"name": "k", "type": {"type": "intrinsic", "name": "string"}}], "type": number()}]}});
    assert_eq!(rendered(&object), "{ a?: number; [k: string]: number }");
    assert_eq!(
        rendered(&json!({"type": "reflection", "declaration": {}})),
        "{}"
    );
}

#[test]
fn advanced_types_render() {
    let item_value = json!({"type": "reference", "name": "T"});
    assert_eq!(
        rendered(
            &json!({"type": "conditional", "checkType": item_value, "extendsType": number(), "trueType": item_value, "falseType": number()})
        ),
        "T extends number ? T : number"
    );
    assert_eq!(
        rendered(
            &json!({"type": "indexedAccess", "objectType": item_value, "indexType": {"type": "literal", "value": "a"}})
        ),
        "T[\"a\"]"
    );
    assert_eq!(
        rendered(&json!({"type": "query", "queryType": {"type": "reference", "name": "x"}})),
        "typeof x"
    );
    assert_eq!(
        rendered(
            &json!({"type": "predicate", "name": "v", "asserts": true, "targetType": number()})
        ),
        "asserts v is number"
    );
    assert_eq!(
        rendered(
            &json!({"type": "mapped", "parameter": "K", "parameterType": item_value, "templateType": number(), "readonlyModifier": "+", "optionalModifier": "-"})
        ),
        "{ readonly [K in T]-?: number }"
    );
    assert_eq!(
        rendered(&json!({"type": "templateLiteral", "head": "a-", "tail": [[number(), ""]]})),
        "`a-${number}`"
    );
    assert_eq!(
        rendered(&json!({"type": "inferred", "name": "U", "constraint": number()})),
        "infer U extends number"
    );
    assert_eq!(
        rendered(&json!({"type": "optional", "elementType": number()})),
        "number?"
    );
    assert_eq!(
        rendered(
            &json!({"type": "rest", "elementType": {"type": "array", "elementType": number()}})
        ),
        "...number[]"
    );
    assert_eq!(
        rendered(
            &json!({"type": "intersection", "types": [item_value, {"type": "union", "types": [number(), item_value]}]})
        ),
        "T & (number | T)"
    );
}

#[test]
fn unsupported_types_fail() {
    let unknown_kind = render_type(&json!({"type": "mystery"})).expect_err("unsupported");
    assert_eq!(
        unknown_kind.to_string(),
        "unsupported TypeDoc type kind 'mystery'"
    );
    let missing_field = render_type(&json!({"type": "array"})).expect_err("missing field");
    assert_eq!(
        missing_field.to_string(),
        "TypeDoc type 'array' has no 'elementType'"
    );
}

#[test]
fn a_symbol_without_sources_is_an_error_naming_it() {
    let mut bare = scale();
    let _unused3 = bare["signatures"][0]
        .as_object_mut()
        .expect("signature")
        .remove("sources");
    let _unused4 = bare.as_object_mut().expect("node").remove("sources");
    let error = convert(&project(&json!([bare])), &settings()).expect_err("no sources");
    let TypescriptExtractError::NoSources { ref qualified } = error else {
        panic!("{error:?}");
    };
    assert_eq!(qualified, "scale");
}

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn parse_reads_one_flat_flag_set() {
    let options = parse(&args(&[
        "--typedoc",
        "a",
        "--out",
        "b",
        "--package",
        "p",
        "--source-prefix",
        "lib",
        "--config",
        "c",
    ]))
    .expect("parses");
    assert_eq!(
        options,
        Options {
            config: "c".to_owned(),
            out: "b".to_owned(),
            package: "p".to_owned(),
            source_prefix: "lib".to_owned(),
            typedoc: "a".to_owned(),
        }
    );
    assert!(usage().contains("typescript_extract"));
}

#[test]
fn run_writes_a_valid_shard_and_reports_file_errors() {
    let scratch = dx_test_scratch::tempdir("dx-docs-ts-run");
    let dir = scratch.path();
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let options = |typedoc: String, out: String| Options {
        config: "cfg".to_owned(),
        out,
        package: "geo".to_owned(),
        source_prefix: "lib".to_owned(),
        typedoc,
    };
    fs::write(path("ok.json"), project(&json!([scale()]))).expect("write");
    run(&options(path("ok.json"), path("o.pb"))).expect("extracts");
    let bytes = fs::read(path("o.pb")).expect("shard");
    let shard = documentation_ir::decode_shard(&bytes).expect("a valid shard");
    assert_eq!(shard.language, "typescript");
    let missing = run(&options(path("missing.json"), path("o.pb"))).expect_err("missing");
    assert!(
        matches!(
            missing,
            TypescriptExtractError::Read(PathIoError::Read { .. })
        ),
        "{missing:?}"
    );
    fs::write(path("bad.json"), "{").expect("write");
    let malformed = run(&options(path("bad.json"), path("o.pb"))).expect_err("malformed");
    assert!(
        matches!(malformed, TypescriptExtractError::Malformed(_)),
        "{malformed:?}"
    );
    let unwritable = run(&options(path("ok.json"), path("ok.json/o.pb"))).expect_err("unwritable");
    assert!(
        matches!(unwritable, TypescriptExtractError::Write(_)),
        "{unwritable:?}"
    );
}
