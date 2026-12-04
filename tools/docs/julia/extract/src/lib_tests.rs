use super::*;
use serde_json::json;

fn obj(kind: &str, path: &str, name: &str, module: &str) -> Value {
    json!({
        "path": path, "name": name, "module": module, "kind": kind,
        "signatures": [], "doc": format!("Doc of {name}."),
        "file": "src/Geo.jl", "generated": false, "line": 3
    })
}

fn document(objects: Vec<Value>) -> String {
    json!({"format": 1, "julia": "1.12.5", "documenter": "1.20.0", "objects": Value::Array(objects)}).to_string()
}

fn base() -> Vec<Value> {
    vec![
        obj("module", "Geo", "Geo", ""),
        obj("struct", "Geo.Circle", "Circle", "Geo"),
        obj("function", "Geo.area", "area", "Geo"),
    ]
}

fn symbol<'shard>(shard: &'shard DocIr, id: &str) -> &'shard Symbol {
    shard
        .symbols
        .iter()
        .find(|sym| sym.id == format!("julia:geo:{id}"))
        .unwrap_or_else(|| panic!("{id} is missing"))
}

#[test]
fn converts_modules_types_and_functions() {
    let shard = convert(&document(base()), "geo").unwrap();
    assert_eq!(shard.language, "julia");
    assert_eq!(shard.symbols.len(), 3);
    assert_eq!(symbol(&shard, "Geo").kind, i32::from(SymbolKind::Module));
    assert_eq!(symbol(&shard, "Geo.Circle").kind, i32::from(SymbolKind::Class));
    let area = symbol(&shard, "Geo.area");
    assert_eq!(area.kind, i32::from(SymbolKind::Function));
    assert_eq!(area.doc_markdown, "Doc of area.");
    assert_eq!(
        area.relations.as_ref().unwrap().member_of,
        vec!["julia:geo:Geo".to_owned()]
    );
}

#[test]
fn signatures_are_joined_and_modules_get_a_header() {
    let mut objects = base();
    objects[2]["signatures"] = json!(["area(c::Circle)", "area(r::Rect)"]);
    let shard = convert(&document(objects), "geo").unwrap();
    assert_eq!(
        symbol(&shard, "Geo.area").signature_text,
        "area(c::Circle)\narea(r::Rect)"
    );
    assert_eq!(symbol(&shard, "Geo").signature_text, "module Geo");
}

#[test]
fn undocumented_symbols_are_marked_incomplete() {
    let mut objects = base();
    objects[1]["doc"] = json!("");
    let shard = convert(&document(objects), "geo").unwrap();
    let circle = symbol(&shard, "Geo.Circle");
    assert!(
        circle
            .extensions
            .iter()
            .any(|ext| ext.key == KEY_INCOMPLETE && ext.value == b"doc")
    );
}

#[test]
fn rejects_bad_input() {
    let malformed = convert("{", "geo").unwrap_err();
    assert!(matches!(malformed, JuliaExtractError::Malformed(_)));
    assert!(
        malformed
            .to_string()
            .starts_with("Documenter JSON is malformed: "),
        "{malformed}"
    );
    let not_object = convert("[]", "geo").unwrap_err();
    assert!(matches!(
        not_object,
        JuliaExtractError::NotObject { at: _ }
    ));
    assert_eq!(not_object.to_string(), "Documenter JSON is not an object");
    let wrong = json!({"format": 2u64, "julia": "1", "documenter": "1", "objects": []}).to_string();
    let unsupported = convert(&wrong, "geo").unwrap_err();
    assert!(matches!(
        unsupported,
        JuliaExtractError::UnsupportedFormat { found: 2 }
    ));
    assert_eq!(
        unsupported.to_string(),
        "Documenter JSON format 2 is not supported, expected 1"
    );
    let empty = convert(&document(vec![]), "geo").unwrap_err();
    assert!(matches!(empty, JuliaExtractError::NoPublicApi { package: _ }));
    assert_eq!(
        empty.to_string(),
        "Documenter JSON lists no public Julia API of package 'geo'"
    );
    let invalid = convert(&document(base()), "a b").unwrap_err();
    assert!(matches!(
        invalid,
        JuliaExtractError::InvalidPackage { package: _ }
    ));
    assert_eq!(invalid.to_string(), "invalid package 'a b'");
    let mut objects = base();
    objects[0]["kind"] = json!("weird");
    let unknown = convert(&document(objects), "geo").unwrap_err();
    assert!(matches!(
        unknown,
        JuliaExtractError::UnknownKind { at: _, kind: _ }
    ));
    assert_eq!(
        unknown.to_string(),
        "Documenter JSON object 0 has unknown kind 'weird'"
    );
}

#[test]
fn run_reports_an_unreadable_input() {
    let options = Options {
        json: "/nonexistent/julia.json".to_owned(),
        package: "geo".to_owned(),
        out: "out".to_owned(),
    };
    let error = run(&options).unwrap_err();
    assert!(matches!(error, JuliaExtractError::Read(_)));
    assert!(
        error
            .to_string()
            .starts_with("cannot read /nonexistent/julia.json: "),
        "{error}"
    );
}

#[test]
fn parse_reads_every_flag() {
    let args = |list: &[&str]| list.iter().map(ToString::to_string).collect::<Vec<_>>();
    let ok = parse(&args(&["--json", "a", "--package", "p", "--out", "o"])).unwrap();
    assert_eq!(ok.package, "p");
}
