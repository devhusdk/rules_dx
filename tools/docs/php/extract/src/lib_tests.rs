use super::*;
use core::str;
use serde_json::json;

const PREFIX: &str = "php:geo:";

fn element(kind: &str, fqsen: &str, name: &str, parent: &str) -> Value {
    json!({
        "type": kind, "fqsen": fqsen, "name": name, "parent": parent,
        "file": "src/Geo.php", "generated": false, "line": 3,
        "summary": format!("Doc of {name}."), "description": "", "tags": [],
        "visibility": "public", "abstract": false, "final": false, "static": false,
        "readonly": false, "superclass": "", "interfaces": [], "traits": [],
        "params": [], "return_type": "", "value_type": "", "value": ""
    })
}

fn with(mut value: Value, key: &str, field: Value) -> Value {
    value[key] = field;
    value
}

fn tag(tag: &str, name: &str, types: &str, text: &str) -> Value {
    json!({"tag": tag, "name": name, "type": types, "text": text})
}

fn document(objects: Vec<Value>) -> Value {
    json!({"format": 1, "php": "8.5.12", "phpdocumentor": "3.10.0", "objects": Value::Array(objects)})
}

fn convert_all(objects: Vec<Value>) -> DocIr {
    convert(&document(objects).to_string(), "geo").unwrap()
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
    shard
        .symbols
        .iter()
        .map(|symbol| symbol.id.as_str())
        .collect()
}

fn extension_of<'sym>(symbol: &'sym Symbol, key: &str) -> Option<&'sym str> {
    symbol
        .extensions
        .iter()
        .find(|extension| extension.key == key)
        .and_then(|extension| str::from_utf8(&extension.value).ok())
}

fn strings_of(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn parse_reads_every_flag() {
    let args = strings_of(&["--json", "a", "--package", "p", "--out", "o"]);
    let options = parse_shard_options(&args).unwrap();
    assert_eq!(options.json, "a");
    assert_eq!(options.package, "p");
    assert_eq!(options.out, "o");
}

#[test]
fn namespaces_become_dotted_escaped_ids() {
    let shard = convert_all(vec![
        element("class", "\\Geo\\Circle", "Circle", ""),
        element("function", "\\Geo\\total()", "total", ""),
    ]);
    assert_eq!(ids(&shard), vec!["php:geo:Geo.Circle", "php:geo:Geo.total"]);
    assert_eq!(symbol(&shard, "Geo.Circle").display_name, "Geo\\Circle");
}

#[test]
fn kinds_signatures_and_members() {
    let class_json = with(
        with(
            element("class", "Geo\\Circle", "Circle", ""),
            "final",
            json!(true),
        ),
        "interfaces",
        json!(["Geo\\Shape"]),
    );
    let method_json = with(
        with(
            element("method", "Geo\\Circle::scale()", "scale", "Geo\\Circle"),
            "params",
            json!([{"name": "factor", "type": "float", "default": "1.0", "variadic": false, "by_ref": false}]),
        ),
        "return_type",
        json!("self"),
    );
    let property_json = with(
        element("property", "Geo\\Circle::$radius", "radius", "Geo\\Circle"),
        "value_type",
        json!("float"),
    );
    let constant_json = with(
        element("constant", "Geo\\Circle::PI", "PI", "Geo\\Circle"),
        "value",
        json!("3.14"),
    );
    let shard = convert_all(vec![
        class_json,
        element("interface", "Geo\\Shape", "Shape", ""),
        method_json,
        property_json,
        constant_json,
    ]);
    let class = symbol(&shard, "Geo.Circle");
    assert_eq!(class.kind, i32::from(SymbolKind::Class));
    assert_eq!(
        class.signature_text,
        "final class Geo\\Circle implements \\Geo\\Shape"
    );
    let relations = class.relations.as_ref().unwrap();
    assert_eq!(relations.implements, vec![format!("{PREFIX}Geo.Shape")]);
    assert_eq!(
        symbol(&shard, "Geo.Shape").kind,
        i32::from(SymbolKind::Interface)
    );
    let method = symbol(&shard, "Geo.Circle.scale");
    assert_eq!(method.kind, i32::from(SymbolKind::Method));
    assert_eq!(
        method.signature_text,
        "public function scale(float $factor = 1.0): self"
    );
    assert_eq!(
        method.relations.as_ref().unwrap().member_of,
        vec![format!("{PREFIX}Geo.Circle")]
    );
    let property = symbol(&shard, "Geo.Circle.~24radius");
    assert_eq!(property.kind, i32::from(SymbolKind::Property));
    assert_eq!(property.signature_text, "public float $radius");
    assert_eq!(property.display_name, "Geo\\Circle::$radius");
    let constant = symbol(&shard, "Geo.Circle.PI");
    assert_eq!(constant.kind, i32::from(SymbolKind::Constant));
    assert_eq!(constant.signature_text, "public const PI = 3.14");
}

#[test]
fn enums_list_their_cases() {
    let unit_json = with(
        element("enum", "Geo\\Unit", "Unit", ""),
        "value_type",
        json!("string"),
    );
    let case_json = with(
        element("case", "Geo\\Unit::Metre", "Metre", "Geo\\Unit"),
        "value",
        json!("'m'"),
    );
    let shard = convert_all(vec![unit_json, case_json]);
    assert_eq!(
        symbol(&shard, "Geo.Unit").signature_text,
        "enum Geo\\Unit: string"
    );
    let case = symbol(&shard, "Geo.Unit.Metre");
    assert_eq!(case.kind, i32::from(SymbolKind::EnumVariant));
    assert_eq!(case.signature_text, "case Metre = 'm'");
}

#[test]
fn hidden_elements_are_dropped() {
    let mut private = element("method", "Geo\\Circle::a()", "a", "Geo\\Circle");
    private["visibility"] = json!("private");
    let internal = with(
        element("method", "Geo\\Circle::b()", "b", "Geo\\Circle"),
        "tags",
        json!([tag("internal", "", "", "")]),
    );
    let hidden_class = with(
        element("class", "Geo\\Hidden", "Hidden", ""),
        "tags",
        json!([tag("ignore", "", "", "")]),
    );
    let member = element("method", "Geo\\Hidden::c()", "c", "Geo\\Hidden");
    let shard = convert_all(vec![
        element("class", "Geo\\Circle", "Circle", ""),
        private,
        internal,
        hidden_class,
        member,
        element("method", "Geo\\Circle::d()", "d", "Geo\\Circle"),
    ]);
    assert_eq!(
        ids(&shard),
        vec!["php:geo:Geo.Circle", "php:geo:Geo.Circle.d"]
    );
}

#[test]
fn docs_params_and_returns_are_read_from_tags() {
    let function = with(
        with(
            with(
                element("function", "Geo\\area()", "area", ""),
                "params",
                json!([{"name": "r", "type": "", "default": "", "variadic": false, "by_ref": false}]),
            ),
            "tags",
            json!([
                tag("param", "r", "float", "The radius."),
                tag("return", "", "float", "The area.")
            ]),
        ),
        "description",
        json!("Longer text.\r\n"),
    );
    let shard = convert_all(vec![function]);
    let area = symbol(&shard, "Geo.area");
    assert_eq!(area.doc_markdown, "Doc of area.\n\nLonger text.");
    assert_eq!(area.params[0].r#type, "float");
    assert_eq!(area.params[0].doc, "The radius.");
    let returns = area.returns.as_ref().unwrap();
    assert_eq!(returns.r#type, "float");
    assert_eq!(returns.doc, "The area.");
    assert_eq!(extension_of(area, KEY_INCOMPLETE), None);
    assert_eq!(
        extension_of(area, KEY_CONFIG),
        Some("php=8.5.12;phpdocumentor=3.10.0;format=1")
    );
}

#[test]
fn missing_docs_are_marked_incomplete() {
    let mut function = element("function", "Geo\\bare()", "bare", "");
    function["summary"] = json!("");
    function["params"] =
        json!([{"name": "x", "type": "", "default": "", "variadic": false, "by_ref": false}]);
    let shard = convert_all(vec![function]);
    assert_eq!(
        extension_of(symbol(&shard, "Geo.bare"), KEY_INCOMPLETE),
        Some("doc;params=x;param_types=x;return_type")
    );
}

#[test]
fn constructors_need_no_return() {
    let ctor_json = element("method", "Geo\\C::__construct()", "__construct", "Geo\\C");
    let shard = convert_all(vec![element("class", "Geo\\C", "C", ""), ctor_json]);
    let ctor = symbol(&shard, "Geo.C.__construct");
    assert!(ctor.returns.is_none());
    assert_eq!(extension_of(ctor, KEY_INCOMPLETE), None);
}

#[test]
fn rejects_malformed_input() {
    assert!(matches!(
        convert("{", "geo"),
        Err(PhpExtractError::Malformed(_))
    ));
    let object_error = convert("[]", "geo").unwrap_err();
    assert!(matches!(object_error, PhpExtractError::NotObject(_)));
    assert_eq!(object_error.to_string(), "php_dump JSON is not an object");
    let wrong = json!({"format": 2i32, "php": "", "phpdocumentor": "", "objects": []});
    assert!(matches!(
        convert(&wrong.to_string(), "geo"),
        Err(PhpExtractError::UnsupportedFormat(2))
    ));
    assert!(matches!(
        convert(&document(vec![]).to_string(), "bad pkg"),
        Err(PhpExtractError::InvalidPackage(_))
    ));
    assert!(matches!(
        convert(&document(vec![]).to_string(), "geo"),
        Err(PhpExtractError::NoPublicApi(_))
    ));
    let unknown = document(vec![element("alien", "A", "A", "")]);
    let error = convert(&unknown.to_string(), "geo").unwrap_err();
    assert!(matches!(error, PhpExtractError::UnknownType(..)));
    assert_eq!(
        error.to_string(),
        "php_dump JSON object 0 has unknown type 'alien'"
    );
    let mut list = document(vec![]);
    list["objects"] = json!({});
    assert_eq!(
        convert(&list.to_string(), "geo").unwrap_err().to_string(),
        "php_dump JSON 'objects' is not a list"
    );
}

#[test]
fn run_reports_the_unreadable_path() {
    let options = ShardOptions {
        json: "/nonexistent/php_dump.json".to_owned(),
        out: "/nonexistent/out.json".to_owned(),
        package: "geo".to_owned(),
    };
    let error = run(&options).unwrap_err();
    assert!(matches!(error, PhpExtractError::Read(_)));
    assert!(
        error
            .to_string()
            .starts_with("cannot read /nonexistent/php_dump.json: ")
    );
}
