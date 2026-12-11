use super::*;
use serde_json::json;

fn obj(kind: &str, path: &str, parent: &str) -> Value {
    let name = path.rsplit('.').next().unwrap_or(path);
    json!({
        "kind": kind, "path": path, "name": name, "parent": parent,
        "doc": format!("Doc of {name}."), "signature": format!("{kind} {name}"),
        "file": "src/geo.f90", "line": 3, "params": [], "returns": null, "extends": ""
    })
}

fn with(mut value: Value, key: &str, field: Value) -> Value {
    value[key] = field;
    value
}

fn document(objects: Vec<Value>) -> String {
    json!({"format": 1, "ford": "7.0.13", "python": "3.12", "objects": Value::Array(objects)})
        .to_string()
}

fn ids(shard: &DocIr) -> Vec<&str> {
    shard.symbols.iter().map(|item| item.id.as_str()).collect()
}

fn find<'a>(shard: &'a DocIr, id: &str) -> &'a Symbol {
    shard
        .symbols
        .iter()
        .find(|item| item.id == id)
        .unwrap_or_else(|| panic!("{id} is missing: {:?}", ids(shard)))
}

#[test]
fn converts_modules_types_and_procedures() {
    let function = with(
        with(
            obj("function", "geo.area", "geo"),
            "params",
            json!([{"name": "r", "type": "real", "intent": "in", "optional": false, "doc": "Radius."}]),
        ),
        "returns",
        json!({"type": "real", "doc": ""}),
    );
    let shard = convert(
        &document(vec![
            obj("module", "geo", ""),
            obj("type", "geo.shape_t", "geo"),
            obj("component", "geo.shape_t.name", "geo.shape_t"),
            function,
        ]),
        "geo",
    )
    .unwrap();
    assert_eq!(shard.language, "fortran");
    assert_eq!(
        ids(&shard),
        [
            "fortran:geo:geo",
            "fortran:geo:geo.area",
            "fortran:geo:geo.shape_t",
            "fortran:geo:geo.shape_t.name",
        ]
    );
    let area = find(&shard, "fortran:geo:geo.area");
    assert_eq!(area.kind, i32::from(SymbolKind::Function));
    assert_eq!(area.params[0].name, "r");
    assert_eq!(area.returns.as_ref().unwrap().r#type, "real");
    let name = find(&shard, "fortran:geo:geo.shape_t.name");
    assert_eq!(name.kind, i32::from(SymbolKind::Field));
    assert_eq!(
        name.relations.as_ref().unwrap().member_of,
        ["fortran:geo:geo.shape_t"]
    );
}

#[test]
fn marks_missing_docs_incomplete() {
    let bare = with(obj("subroutine", "geo.run", "geo"), "doc", json!(""));
    let shard = convert(&document(vec![obj("module", "geo", ""), bare]), "geo").unwrap();
    let run = find(&shard, "fortran:geo:geo.run");
    let note = run
        .extensions
        .iter()
        .find(|item| item.key == KEY_INCOMPLETE)
        .unwrap();
    assert_eq!(note.value, b"doc");
}

#[test]
fn links_extended_types() {
    let child = with(obj("type", "geo.sq_t", "geo"), "extends", json!("shape_t"));
    let shard = convert(
        &document(vec![
            obj("module", "geo", ""),
            obj("type", "geo.shape_t", "geo"),
            child,
        ]),
        "geo",
    )
    .unwrap();
    let child_symbol = find(&shard, "fortran:geo:geo.sq_t");
    assert_eq!(
        child_symbol.relations.as_ref().unwrap().implements,
        ["fortran:geo:geo.shape_t"]
    );
}

#[test]
fn constants_follow_the_parameter_attribute() {
    let constant = with(
        obj("variable", "geo.pi", "geo"),
        "signature",
        json!("real, parameter :: pi = 3.14"),
    );
    let shard = convert(
        &document(vec![
            obj("module", "geo", ""),
            constant,
            obj("variable", "geo.n", "geo"),
        ]),
        "geo",
    )
    .unwrap();
    assert_eq!(
        find(&shard, "fortran:geo:geo.pi").kind,
        i32::from(SymbolKind::Constant)
    );
    assert_eq!(
        find(&shard, "fortran:geo:geo.n").kind,
        i32::from(SymbolKind::Variable)
    );
}

#[test]
fn rejects_bad_input() {
    let malformed = convert("{", "geo").unwrap_err();
    assert!(matches!(malformed, FortranExtractError::Malformed(_)));
    assert_eq!(
        malformed.to_string(),
        "FORD JSON is malformed: EOF while parsing an object at line 1 column 1"
    );
    let no_api = convert(&document(vec![]), "geo").unwrap_err();
    assert!(matches!(no_api, FortranExtractError::NoPublicApi { .. }));
    assert_eq!(
        no_api.to_string(),
        "FORD JSON lists no public Fortran API of package 'geo'"
    );
    let bad_package = convert(&document(vec![obj("module", "geo", "")]), "a b").unwrap_err();
    assert!(matches!(
        bad_package,
        FortranExtractError::InvalidPackage { .. }
    ));
    assert_eq!(bad_package.to_string(), "invalid package 'a b'");
    let twice = document(vec![obj("module", "geo", ""), obj("module", "geo", "")]);
    let repeated = convert(&twice, "geo").unwrap_err();
    assert!(matches!(repeated, FortranExtractError::RepeatedPath { .. }));
    assert_eq!(
        repeated.to_string(),
        "FORD JSON object 1 repeats the path 'geo'"
    );
    let unknown = document(vec![obj("block", "geo", "")]);
    let unknown_kind = convert(&unknown, "geo").unwrap_err();
    assert!(matches!(
        unknown_kind,
        FortranExtractError::UnknownKind { .. }
    ));
    assert_eq!(
        unknown_kind.to_string(),
        "FORD JSON object 0 has unknown kind 'block'"
    );
    let format = json!({"format": 2i32, "ford": "x", "objects": []}).to_string();
    let unsupported = convert(&format, "geo").unwrap_err();
    assert!(matches!(
        unsupported,
        FortranExtractError::UnsupportedFormat { found: 2 }
    ));
    assert_eq!(
        unsupported.to_string(),
        "FORD JSON format 2 is not supported, expected 1"
    );
    let mut returns = obj("function", "geo.area", "geo");
    returns["returns"] = json!(1i32);
    let returns_error = convert(&document(vec![returns]), "geo").unwrap_err();
    assert!(matches!(
        returns_error,
        FortranExtractError::ReturnsNotObject { .. }
    ));
    assert_eq!(
        returns_error.to_string(),
        "FORD JSON object 0 'returns' is neither null nor an object"
    );
    let objects = json!({"format": 1i32, "ford": "x", "objects": {}}).to_string();
    let objects_error = convert(&objects, "geo").unwrap_err();
    assert!(matches!(objects_error, FortranExtractError::Json(_)));
    assert_eq!(
        objects_error.to_string(),
        "FORD JSON 'objects' is not a list"
    );
}

#[test]
fn run_reports_an_unreadable_input() {
    let options = ShardOptions {
        json: "/nonexistent/fortran.json".to_owned(),
        out: "out".to_owned(),
        package: "geo".to_owned(),
    };
    let error = run(&options).unwrap_err();
    assert!(matches!(error, FortranExtractError::Read(_)));
    assert!(
        error
            .to_string()
            .starts_with("cannot read /nonexistent/fortran.json: "),
        "{error}"
    );
}

#[test]
fn parses_arguments() {
    let args: Vec<String> = ["--json", "a", "--package", "p", "--out", "o"]
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(parse_shard_options(&args).unwrap().package, "p");
}
