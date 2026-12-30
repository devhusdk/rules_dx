use serde_json::{Value, json};

use super::{
    Options, PathIoError, RustExtractError, Source, crate_sources, extract, map_source, parse, ty,
};
use documentation_ir::proto::DocIr;
use documentation_ir::proto::Symbol;
use documentation_ir::proto::SymbolKind;
use rustdoc_types::{FORMAT_VERSION, Type};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

fn sources() -> Vec<Source> {
    vec![
        Source {
            exec_path: "pkg/src/lib.rs".to_owned(),
            file: "pkg/src/lib.rs".to_owned(),
            generated: false,
        },
        Source {
            exec_path: "bazel-out/k8/bin/pkg/build.out_dir/".to_owned(),
            file: "pkg/build.out_dir/".to_owned(),
            generated: true,
        },
    ]
}

fn span(file: &str, line: u64) -> Value {
    json!({"filename": file, "begin": [line, 1], "end": [line, 9]})
}

fn item(id: u32, name: Option<&str>, visibility: &str, docs: Option<&str>, inner: Value) -> Value {
    let mut value = json!({
        "id": id,
        "crate_id": 0i32,
        "name": name,
        "span": span("pkg/src/lib.rs", u64::from(id) + 1),
        "visibility": visibility,
        "docs": docs,
        "links": {},
        "attrs": [],
        "deprecation": null,
    });
    value["inner"] = inner;
    value
}

fn no_generics() -> Value {
    json!({"params": [], "where_predicates": []})
}

fn function(inputs: Value, output: Value) -> Value {
    let mut value = json!({"function": {
        "sig": {"is_c_variadic": false},
        "generics": no_generics(),
        "header": {"is_const": false, "is_unsafe": false, "is_async": false, "abi": "Rust"},
        "has_body": true,
    }});
    value["function"]["sig"]["inputs"] = inputs;
    value["function"]["sig"]["output"] = output;
    value
}

fn crate_json(items: Vec<Value>, root_items: &[u32]) -> Value {
    let mut index = serde_json::Map::new();
    let _unused = index.insert(
        "100".to_owned(),
        item(
            100,
            Some("demo"),
            "public",
            Some("Crate docs."),
            json!({"module": {"is_crate": true, "items": root_items, "is_stripped": false}}),
        ),
    );
    for entry in items {
        let _unused2 = index.insert(entry["id"].to_string(), entry);
    }
    json!({
        "root": 100,
        "crate_version": null,
        "includes_private": false,
        "index": index,
        "paths": {},
        "external_crates": {},
        "target": {"triple": "x86_64-unknown-linux-gnu", "target_features": []},
        "format_version": FORMAT_VERSION,
    })
}

fn demo() -> Value {
    let u64_ty = json!({"primitive": "u64"});
    crate_json(
        vec![
            item(
                1,
                Some("add"),
                "public",
                Some("Adds."),
                function(json!([["left", u64_ty], ["right", u64_ty]]), u64_ty),
            ),
            item(
                2,
                Some("hidden"),
                "default",
                None,
                function(json!([]), Value::Null),
            ),
            item(
                3,
                Some("shapes"),
                "public",
                None,
                json!({"module": {"is_crate": false, "items": [4], "is_stripped": false}}),
            ),
            item(
                4,
                Some("Circle"),
                "public",
                Some("A circle."),
                json!({"struct": {
                    "kind": {"plain": {"fields": [5], "has_stripped_fields": false}},
                    "generics": no_generics(),
                    "impls": [6],
                }}),
            ),
            item(
                5,
                Some("radius"),
                "public",
                None,
                json!({"struct_field": {"primitive": "f64"}}),
            ),
            item(
                6,
                None,
                "default",
                None,
                json!({"impl": {
                    "is_unsafe": false,
                    "generics": no_generics(),
                    "provided_trait_methods": [],
                    "trait": null,
                    "for": {"resolved_path": {"path": "Circle", "id": 4, "args": null}},
                    "items": [7],
                    "is_negative": false,
                    "is_synthetic": false,
                    "blanket_impl": null,
                }}),
            ),
            item(
                7,
                Some("area"),
                "public",
                Some("Area."),
                function(
                    json!([["self", {"borrowed_ref": {"lifetime": null, "is_mutable": false, "type": {"generic": "Self"}}}]]),
                    json!({"primitive": "f64"}),
                ),
            ),
            item(
                8,
                None,
                "public",
                None,
                json!({"use": {"source": "shapes::Circle", "name": "Circle", "id": 4, "is_glob": false}}),
            ),
        ],
        &[1, 2, 3, 8],
    )
}

fn run(value: &Value) -> Result<DocIr, RustExtractError> {
    extract(&value.to_string(), "demo", "demo", &sources())
}

#[test]
fn parse_reads_every_flag() {
    let full = args(&[
        "--json",
        "a.json",
        "--package",
        "p",
        "--crate",
        "c",
        "--srcs-file",
        "s",
        "--crate-type",
        "cdylib",
        "--generated",
        "g1",
        "--generated",
        "g2",
        "--out",
        "o",
    ]);
    assert_eq!(
        parse(&full),
        Ok(Options {
            json: "a.json".to_owned(),
            package: "p".to_owned(),
            krate: "c".to_owned(),
            crate_type: "cdylib".to_owned(),
            srcs_file: "s".to_owned(),
            generated: vec!["g1".to_owned(), "g2".to_owned()],
            out: "o".to_owned(),
        })
    );
}

#[test]
fn crate_sources_mark_listed_docs_paths_generated() {
    let text = "pkg/src/lib.rs\tpkg/src/lib.rs\t0\nbazel-out/k8/bin/pkg/build.out_dir/\tpkg/build.out_dir/\t1\n";
    assert_eq!(crate_sources(text, &[]), Ok(sources()));
    let marked = crate_sources(text, &["pkg/src/lib.rs".to_owned()]).expect("sources");
    assert_eq!(
        marked.iter().map(|item| item.generated).collect::<Vec<_>>(),
        vec![true, true]
    );
    for line in ["a\tb", "a\tb\tyes"] {
        let error = crate_sources(&format!("{line}\n"), &[]).expect_err("malformed");
        assert_eq!(error.line, line);
    }
}

#[test]
fn sources_map_by_exact_path_suffix_or_out_dir() {
    let sources = sources();
    assert_eq!(
        map_source(&sources, "pkg/src/lib.rs"),
        Some(("pkg/src/lib.rs".to_owned(), false))
    );
    assert_eq!(
        map_source(&sources, "./pkg/src/lib.rs"),
        Some(("pkg/src/lib.rs".to_owned(), false))
    );
    assert_eq!(
        map_source(&sources, "pkg/src\\lib.rs"),
        Some(("pkg/src/lib.rs".to_owned(), false))
    );
    assert_eq!(
        map_source(&sources, "/execroot/_main/pkg/src/lib.rs"),
        Some(("pkg/src/lib.rs".to_owned(), false))
    );
    assert_eq!(
        map_source(
            &sources,
            "/remote/bazel-out/k8/bin/pkg/build.out_dir/gen.rs"
        ),
        Some(("pkg/build.out_dir/gen.rs".to_owned(), true))
    );
    assert_eq!(map_source(&sources, "pkg/src/other.rs"), None);
    assert_eq!(map_source(&sources, "xpkg/src/lib.rs"), None);
}

#[test]
fn public_items_become_sorted_symbols_with_signatures_and_aliases() {
    let shard = run(&demo()).expect("extract");
    assert_eq!(shard.language, "rust");
    assert_eq!(shard.package, "demo");
    let ids: Vec<&str> = shard.symbols.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "rust:demo:add",
            "rust:demo:shapes",
            "rust:demo:shapes.Circle",
            "rust:demo:shapes.Circle.area",
            "rust:demo:shapes.Circle.radius",
        ]
    );
    let add = &shard.symbols[0];
    assert_eq!(
        add.signature_text,
        "pub fn add(left: u64, right: u64) -> u64"
    );
    assert_eq!(add.doc_markdown, "Adds.");
    assert_eq!(add.kind, i32::from(SymbolKind::Function));
    let source = add.source.as_ref().expect("source");
    assert_eq!(
        (source.file.as_str(), source.line, source.generated),
        ("pkg/src/lib.rs", 2, false)
    );
    let circle = &shard.symbols[2];
    assert_eq!(circle.signature_text, "pub struct Circle { .. }");
    let relations = circle.relations.as_ref().expect("relations");
    assert_eq!(relations.reexported_as, vec!["rust:demo:Circle".to_owned()]);
    let area = &shard.symbols[3];
    assert_eq!(area.signature_text, "pub fn area(&self) -> f64");
    assert_eq!(area.kind, i32::from(SymbolKind::Method));
    assert_eq!(
        area.relations.as_ref().map(|item| item.member_of.clone()),
        Some(vec!["rust:demo:shapes.Circle".to_owned()])
    );
    assert_eq!(shard.symbols[4].signature_text, "pub radius: f64");
}

#[test]
fn a_reexport_of_a_private_module_item_becomes_its_canonical_symbol() {
    let mut value = demo();
    value["index"]["3"]["visibility"] = json!("default");
    let shard = run(&value).expect("extract");
    let ids: Vec<&str> = shard.symbols.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "rust:demo:Circle",
            "rust:demo:Circle.area",
            "rust:demo:Circle.radius",
            "rust:demo:add",
        ]
    );
    assert!(
        shard.symbols[0]
            .relations
            .as_ref()
            .is_none_or(|item| item.reexported_as.is_empty())
    );
}

#[test]
fn an_external_reexport_keeps_its_use_statement() {
    let mut value = demo();
    value["index"]["8"]["inner"]["use"] =
        json!({"source": "std::fmt::Write", "name": "Writer", "id": 999i32, "is_glob": false});
    let shard = run(&value).expect("extract");
    let writer = shard
        .symbols
        .iter()
        .find(|item| item.id == "rust:demo:Writer")
        .expect("re-export");
    assert_eq!(writer.signature_text, "pub use std::fmt::Write as Writer;");
    assert_eq!(writer.source.as_ref().map(|item| item.line), Some(9));
}

#[test]
fn bad_input_fails_without_a_shard() {
    let malformed = extract("{", "demo", "demo", &sources()).expect_err("malformed");
    assert!(
        matches!(malformed, RustExtractError::Malformed(_)),
        "{malformed:?}"
    );
    assert!(
        malformed
            .to_string()
            .starts_with("malformed rustdoc JSON: "),
        "{malformed}"
    );

    let mut version = demo();
    version["format_version"] = json!(FORMAT_VERSION - 1);
    let old = run(&version).expect_err("old format");
    assert!(
        matches!(old, RustExtractError::FormatVersion { found: Some(found) } if found == u64::from(FORMAT_VERSION - 1)),
        "{old:?}"
    );
    assert_eq!(
        old.to_string(),
        format!(
            "rustdoc JSON format_version {} is not the supported {FORMAT_VERSION}",
            FORMAT_VERSION - 1
        )
    );

    let mut unversioned = demo();
    drop(
        unversioned
            .as_object_mut()
            .expect("object")
            .remove("format_version"),
    );
    assert_eq!(
        run(&unversioned).expect_err("no format").to_string(),
        format!("rustdoc JSON format_version none is not the supported {FORMAT_VERSION}")
    );

    let mut missing = demo();
    missing["index"]["1"]["span"] = span("other/src/lib.rs", 4);
    let foreign = run(&missing).expect_err("foreign source");
    assert!(
        matches!(foreign, RustExtractError::NotCrateSource { .. }),
        "{foreign:?}"
    );
    assert_eq!(
        foreign.to_string(),
        "source 'other/src/lib.rs' of 'add' is not a crate source"
    );

    let empty = crate_json(
        vec![item(
            2,
            Some("hidden"),
            "default",
            None,
            function(json!([]), Value::Null),
        )],
        &[2],
    );
    let no_api = run(&empty).expect_err("no public API");
    assert!(
        matches!(no_api, RustExtractError::NoPublicApi { .. }),
        "{no_api:?}"
    );
    assert_eq!(no_api.to_string(), "crate 'demo' has no public API");

    let other = extract(&demo().to_string(), "demo", "other", &sources()).expect_err("other");
    assert!(
        matches!(other, RustExtractError::ForeignCrate { .. }),
        "{other:?}"
    );
    assert_eq!(
        other.to_string(),
        "rustdoc JSON documents 'demo', not crate 'other'"
    );
}

#[test]
fn run_reports_an_unreadable_json() {
    let scratch = dx_test_scratch::tempdir("rust-extract-missing-");
    let missing = scratch.path().join("missing.json");
    let options = Options {
        json: missing.display().to_string(),
        out: scratch.path().join("out.bin").display().to_string(),
        package: "demo".to_owned(),
        krate: "demo".to_owned(),
        crate_type: String::new(),
        srcs_file: scratch.path().join("srcs.tsv").display().to_string(),
        generated: Vec::new(),
    };
    let error = super::run(&options).expect_err("missing json");
    assert!(
        matches!(error, RustExtractError::Read(PathIoError::Read { ref path, .. }) if *path == missing),
        "{error:?}"
    );
}

#[test]
fn types_print_as_source_text() {
    let parse_ty = |value: Value| -> Type { serde_json::from_value(value).expect("type") };
    assert_eq!(
        ty(&parse_ty(
            json!({"borrowed_ref": {"lifetime": "'a", "is_mutable": true, "type": {"slice": {"primitive": "u8"}}}})
        )),
        "&'a mut [u8]"
    );
    assert_eq!(
        ty(&parse_ty(
            json!({"resolved_path": {"path": "Vec", "id": 1i32, "args": {"angle_bracketed": {"args": [{"type": {"generic": "T"}}], "constraints": []}}}})
        )),
        "Vec<T>"
    );
    assert_eq!(
        ty(&parse_ty(json!({"tuple": [{"primitive": "u8"}]}))),
        "(u8,)"
    );
    assert_eq!(
        ty(&parse_ty(
            json!({"array": {"type": {"primitive": "u8"}, "len": "4"}})
        )),
        "[u8; 4]"
    );
    assert_eq!(
        ty(&parse_ty(
            json!({"raw_pointer": {"is_mutable": false, "type": {"generic": "T"}}})
        )),
        "*const T"
    );
}

fn module_item(id: u32, name: &str, items: &[u32]) -> Value {
    item(
        id,
        Some(name),
        "public",
        None,
        json!({"module": {"is_crate": false, "items": items, "is_stripped": false}}),
    )
}

fn fn_item(id: u32, name: &str) -> Value {
    item(
        id,
        Some(name),
        "public",
        None,
        function(json!([]), Value::Null),
    )
}

fn struct_item(id: u32, name: &str, fields: &[u32], impls: &[u32]) -> Value {
    item(
        id,
        Some(name),
        "public",
        None,
        json!({"struct": {
            "kind": {"plain": {"fields": fields, "has_stripped_fields": false}},
            "generics": no_generics(),
            "impls": impls,
        }}),
    )
}

fn field_item(id: u32, name: &str) -> Value {
    item(
        id,
        Some(name),
        "public",
        None,
        json!({"struct_field": {"primitive": "f64"}}),
    )
}

fn impl_item(id: u32, owner: u32, items: &[u32]) -> Value {
    item(
        id,
        None,
        "default",
        None,
        json!({"impl": {
            "is_unsafe": false,
            "generics": no_generics(),
            "provided_trait_methods": [],
            "trait": null,
            "for": {"resolved_path": {"path": "T", "id": owner, "args": null}},
            "items": items,
            "is_negative": false,
            "is_synthetic": false,
            "blanket_impl": null,
        }}),
    )
}

fn use_item(id: u32, source: &str, name: &str, target: Option<u32>, glob: bool) -> Value {
    item(
        id,
        None,
        "public",
        None,
        json!({"use": {"source": source, "name": name, "id": target, "is_glob": glob}}),
    )
}

fn ids(value: &Value) -> Vec<String> {
    run(value)
        .expect("extract")
        .symbols
        .into_iter()
        .map(|symbol| symbol.id)
        .collect()
}

fn symbol(shard: &DocIr, id: &str) -> Symbol {
    shard
        .symbols
        .iter()
        .find(|symbol| symbol.id == id)
        .unwrap_or_else(|| panic!("missing {id}"))
        .clone()
}

#[test]
fn a_module_and_a_function_with_one_name_keep_the_type_id_plain() {
    let value = crate_json(vec![fn_item(1, "foo"), module_item(2, "foo", &[])], &[1, 2]);
    assert_eq!(ids(&value), vec!["rust:demo:foo", "rust:demo:foo@fn"]);
    let shard = run(&value).expect("extract");
    assert_eq!(
        symbol(&shard, "rust:demo:foo").kind,
        i32::from(SymbolKind::Module)
    );
}

#[test]
fn a_field_and_methods_of_one_name_get_tags_in_source_order() {
    let value = crate_json(
        vec![
            struct_item(1, "Point", &[2], &[3, 5, 7]),
            field_item(2, "x"),
            impl_item(3, 1, &[4]),
            fn_item(4, "x"),
            impl_item(5, 1, &[6]),
            fn_item(6, "x"),
            impl_item(7, 1, &[8]),
            fn_item(8, "x"),
        ],
        &[1],
    );
    let expected = vec![
        "rust:demo:Point",
        "rust:demo:Point.x",
        "rust:demo:Point.x@method",
        "rust:demo:Point.x@method-2",
        "rust:demo:Point.x@method-3",
    ];
    assert_eq!(ids(&value), expected);
    let shard = run(&value).expect("extract");
    for id in &expected[1..] {
        let relations = symbol(&shard, id).relations.expect("relations");
        assert_eq!(relations.member_of, vec!["rust:demo:Point".to_owned()]);
    }
    assert_eq!(
        symbol(&shard, "rust:demo:Point.x").kind,
        i32::from(SymbolKind::Field)
    );
}

#[test]
fn a_variant_wins_over_a_method_of_the_same_name() {
    let value = crate_json(
        vec![
            item(
                1,
                Some("Kind"),
                "public",
                None,
                json!({"enum": {
                    "generics": no_generics(),
                    "has_stripped_variants": false,
                    "variants": [2i32],
                    "impls": [3i32],
                }}),
            ),
            item(
                2,
                Some("A"),
                "default",
                None,
                json!({"variant": {"kind": "plain", "discriminant": null}}),
            ),
            impl_item(3, 1, &[4]),
            fn_item(4, "A"),
        ],
        &[1],
    );
    assert_eq!(
        ids(&value),
        vec![
            "rust:demo:Kind",
            "rust:demo:Kind.A",
            "rust:demo:Kind.A@method"
        ]
    );
}

#[test]
fn ids_do_not_depend_on_the_order_rustdoc_lists_items() {
    let items = vec![
        struct_item(1, "Point", &[2], &[3, 5]),
        field_item(2, "x"),
        impl_item(3, 1, &[4]),
        fn_item(4, "x"),
        impl_item(5, 1, &[6]),
        fn_item(6, "x"),
        fn_item(9, "foo"),
        module_item(10, "foo", &[]),
    ];
    let forward = crate_json(items.clone(), &[1, 9, 10]);
    let mut shuffled = items;
    shuffled.reverse();
    let mut reversed = crate_json(shuffled, &[10, 9, 1]);
    reversed["index"]["1"]["inner"]["struct"]["impls"] = json!([5i32, 3i32]);
    assert_eq!(run(&forward).expect("a"), run(&reversed).expect("b"));
}

#[test]
fn a_reexport_in_another_namespace_gets_a_tag_and_is_listed() {
    let value = crate_json(
        vec![
            module_item(3, "foo", &[4]),
            fn_item(4, "foo"),
            use_item(8, "foo::foo", "foo", Some(4), false),
        ],
        &[3, 8],
    );
    assert_eq!(ids(&value), vec!["rust:demo:foo", "rust:demo:foo.foo"]);
    let shard = run(&value).expect("extract");
    let relations = symbol(&shard, "rust:demo:foo.foo")
        .relations
        .expect("relations");
    assert_eq!(relations.reexported_as, vec!["rust:demo:foo@fn".to_owned()]);
}

#[test]
fn a_glob_of_a_local_enum_reexports_its_variants() {
    let value = crate_json(
        vec![
            item(
                1,
                Some("Kind"),
                "public",
                None,
                json!({"enum": {
                    "generics": no_generics(),
                    "has_stripped_variants": false,
                    "variants": [2i32, 3i32],
                    "impls": [],
                }}),
            ),
            item(
                2,
                Some("A"),
                "default",
                None,
                json!({"variant": {"kind": "plain", "discriminant": null}}),
            ),
            item(
                3,
                Some("B"),
                "default",
                None,
                json!({"variant": {"kind": "plain", "discriminant": null}}),
            ),
            use_item(8, "self::Kind", "Kind", Some(1), true),
        ],
        &[1, 8],
    );
    let shard = run(&value).expect("extract");
    assert_eq!(
        symbol(&shard, "rust:demo:Kind.A")
            .relations
            .expect("relations")
            .reexported_as,
        vec!["rust:demo:A".to_owned()]
    );
    assert_eq!(
        symbol(&shard, "rust:demo:Kind.B")
            .relations
            .expect("relations")
            .reexported_as,
        vec!["rust:demo:B".to_owned()]
    );
}

#[test]
fn a_glob_of_a_foreign_module_becomes_one_glob_symbol() {
    let value = crate_json(vec![use_item(8, "core::cmp", "cmp", None, true)], &[8]);
    let shard = run(&value).expect("extract");
    assert_eq!(
        shard
            .symbols
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        vec!["rust:demo:cmp@glob"]
    );
    assert_eq!(shard.symbols[0].signature_text, "pub use core::cmp::*;");
}

#[test]
fn glob_names_follow_rusts_shadowing_rules() {
    let shadowed = crate_json(
        vec![
            module_item(1, "m", &[2]),
            struct_item(2, "S", &[], &[]),
            struct_item(3, "S", &[], &[]),
            use_item(8, "m", "m", Some(1), true),
        ],
        &[1, 3, 8],
    );
    let shard = run(&shadowed).expect("shadowed");
    assert!(
        symbol(&shard, "rust:demo:m.S")
            .relations
            .is_none_or(|item| item.reexported_as.is_empty())
    );
    let ambiguous = crate_json(
        vec![
            module_item(1, "a", &[2]),
            struct_item(2, "S", &[], &[]),
            module_item(3, "b", &[4]),
            struct_item(4, "S", &[], &[]),
            use_item(8, "a", "a", Some(1), true),
            use_item(9, "b", "b", Some(3), true),
        ],
        &[1, 3, 8, 9],
    );
    let ambiguous_shard = run(&ambiguous).expect("ambiguous");
    for id in ["rust:demo:a.S", "rust:demo:b.S"] {
        assert!(
            symbol(&ambiguous_shard, id)
                .relations
                .is_none_or(|item| item.reexported_as.is_empty())
        );
    }
}

#[test]
fn an_explicit_reexport_in_the_same_namespace_is_an_error() {
    let value = crate_json(
        vec![
            struct_item(1, "S", &[], &[]),
            module_item(2, "m", &[3]),
            struct_item(3, "T", &[], &[]),
            use_item(8, "m::T", "S", Some(3), false),
        ],
        &[1, 2, 8],
    );
    let error = run(&value).expect_err("collision");
    assert!(
        matches!(error, RustExtractError::Collision { ref base, .. } if base == "rust:demo:S"),
        "{error:?}"
    );
}
