use super::parse;
use crate::ModuleFile;
use crate::Value;

#[test]
fn value_accessors_view_only_their_own_variant() {
    let module = parse(
        "demo(name = \"a\", items = [\"x\"], word = True, table = {\"k\": \"v\"}, count = 2, huge = 99999999999)\n",
    );
    let call = module.calls_named("demo").next().expect("call");
    assert_eq!(
        call.arg("name")
            .and_then(Value::as_str_literal)
            .map(|literal| literal.value.as_str()),
        Some("a")
    );
    assert_eq!(
        call.arg("items")
            .and_then(Value::as_list)
            .map(<[Value]>::len),
        Some(1)
    );
    assert_eq!(call.arg("word").and_then(Value::as_ident), Some("True"));
    assert_eq!(call.arg("count").and_then(Value::as_int), Some(2));
    assert_eq!(call.arg("word").and_then(Value::as_int), None);
    assert_eq!(call.arg("huge"), Some(&Value::Computed { line: 1 }));
    assert_eq!(
        call.arg("table")
            .and_then(Value::as_dict)
            .map(<[(Value, Value)]>::len),
        Some(1)
    );
    assert!(call.arg("name").and_then(Value::as_list).is_none());
    assert!(call.arg("items").and_then(Value::as_str_literal).is_none());
    assert!(call.arg("word").and_then(Value::as_dict).is_none());
    assert!(call.arg("table").and_then(Value::as_ident).is_none());
}

fn resolved(build: &str) -> Vec<Value> {
    let bzl = "TABLE = {\"a\": \"//x:a\", \"b\": \"//x:b\"}\nMIXED = {\"a\": \"//x:a\", \"n\": 1}\nTWICE = {\"a\": \"//x:a\"}\nTWICE = {\"a\": \"//x:b\"}\n";
    let file = ModuleFile::parse_build_resolving(build, &|label| {
        (label == ":table.bzl").then(|| bzl.to_owned())
    })
    .expect("parses");
    file.calls()
        .iter()
        .flat_map(|call| call.named.iter().map(|named| named.1.clone()))
        .collect()
}

fn computed(values: &[Value]) -> Vec<bool> {
    values
        .iter()
        .map(|value| {
            !matches!(
                *value,
                Value::Str(_) | Value::List(_) | Value::Dict(_) | Value::Ident(_)
            )
        })
        .collect()
}

#[test]
fn an_index_into_a_loaded_string_dict_reads_as_its_string() {
    let values = resolved("load(\":table.bzl\", \"TABLE\")\nflag(default = TABLE[\"b\"])\n");
    let Some(text) = values.first().and_then(Value::as_str_literal) else {
        panic!("index did not resolve: {values:?}");
    };
    assert_eq!(text.value, "//x:b");
}

#[test]
fn an_index_stays_computed_unless_it_resolves_to_a_string() {
    let values = resolved(
        "load(\":table.bzl\", \"TABLE\", \"MIXED\", \"TWICE\")\nload(\":other.bzl\", \"OTHER\")\nflag(\n    a = TABLE[\"missing\"],\n    b = TABLE[key],\n    c = MIXED[\"a\"],\n    d = TWICE[\"a\"],\n    e = OTHER[\"a\"],\n    f = LOCAL[\"a\"],\n)\n",
    );
    assert_eq!(computed(&values), [true; 6]);
}
