use super::*;
use crate::convert::clean;
use crate::exports::wildcard_match;
use documentation_ir::proto::{DocIr, Symbol};
use serde_json::{Value, json};
use std::fs;

fn settings() -> Settings {
    Settings {
        package: "Demo".to_owned(),
        config: String::new(),
    }
}

fn param(name: &str, ty: Option<&str>, sets: Value) -> Value {
    let mut param = json!({"name": name, "type": ty, "aliases": []});
    param["sets"] = sets;
    param
}

fn set(name: &str, mandatory: bool, position: Option<u32>) -> Value {
    json!({"name": name, "mandatory": mandatory, "position": position, "pipeline": false})
}

fn help(synopsis: &str, description: &str, parameters: Value) -> Value {
    let mut help = json!({
        "synopsis": synopsis,
        "description": description,
        "examples": [],
        "outputs": [],
        "notes": ""
    });
    help["parameters"] = parameters;
    help
}

fn function(name: &str, line: u64) -> Value {
    json!({
        "name": name,
        "line": line,
        "help": help("Does it.", "", json!({})),
        "cmdlet_binding": null,
        "output_types": [],
        "aliases": [],
        "params": []
    })
}

fn file(rel: &str, functions: Vec<Value>) -> Value {
    json!({
        "rel": rel,
        "functions": Value::Array(functions),
        "exports": {"kind": "none", "functions": []},
        "unresolved_uses": []
    })
}

fn api(files: Vec<Value>) -> Value {
    json!({"schema": SCHEMA, "pwsh": "7.5.4", "manifest": null, "files": Value::Array(files)})
}

fn shard(value: &Value) -> DocIr {
    convert(&value.to_string(), &settings()).expect("converts")
}

fn only(value: &Value) -> Symbol {
    let shard = shard(value);
    assert_eq!(shard.symbols.len(), 1);
    shard.symbols[0].clone()
}

fn error(value: &Value) -> PowershellExtractError {
    convert(&value.to_string(), &settings()).expect_err("rejects")
}

fn message(value: &Value) -> String {
    error(value).to_string()
}

fn extension(symbol: &Symbol, key: &str) -> Option<String> {
    symbol
        .extensions
        .iter()
        .find(|ext| ext.key == key)
        .map(|ext| String::from_utf8(ext.value.clone()).expect("utf8"))
}

#[test]
fn signature_plain_function_is_positional_without_common_parameters() {
    let mut func = function("Get-Thing", 1);
    func["params"] = json!([
        param("Name", Some("string"), json!([])),
        param("Force", Some("switch"), json!([])),
        param("Count", None, json!([])),
    ]);
    let symbol = only(&api(vec![file("m.psm1", vec![func])]));
    assert_eq!(
        symbol.signature_text,
        "Get-Thing [[-Name] <string>] [[-Count] <Object>] [-Force]"
    );
}

#[test]
fn signature_lists_default_set_first_then_ordinal() {
    let mut func = function("Add-Entry", 1);
    func["cmdlet_binding"] = json!({"default_set": "Entry", "positional_binding": true});
    func["params"] = json!([
        param(
            "Ledger",
            Some("object"),
            json!([set("__AllParameterSets", true, Some(0))])
        ),
        param(
            "Account",
            Some("string"),
            json!([set("Transfer", true, None)])
        ),
        param("Memo", Some("string"), json!([set("Entry", false, None)])),
        param(
            "Transfer",
            Some("switch"),
            json!([set("Transfer", true, None)])
        ),
    ]);
    let symbol = only(&api(vec![file("m.psm1", vec![func])]));
    assert_eq!(
        symbol.signature_text,
        "Add-Entry [-Ledger] <object> [-Memo <string>] [<CommonParameters>]\n\
         Add-Entry [-Ledger] <object> -Account <string> -Transfer [<CommonParameters>]"
    );
}

#[test]
fn signature_without_positional_binding_names_every_parameter() {
    let mut func = function("Set-Thing", 1);
    func["cmdlet_binding"] = json!({"default_set": null, "positional_binding": false});
    func["params"] = json!([param("Name", Some("string"), json!([]))]);
    let symbol = only(&api(vec![file("m.psm1", vec![func])]));
    assert_eq!(
        symbol.signature_text,
        "Set-Thing [-Name <string>] [<CommonParameters>]"
    );
}

#[test]
fn signature_parameter_attribute_makes_function_advanced() {
    let mut func = function("Get-Thing", 1);
    func["params"] = json!([param(
        "Name",
        Some("string"),
        json!([set("__AllParameterSets", true, None)])
    )]);
    let symbol = only(&api(vec![file("m.psm1", vec![func])]));
    assert_eq!(
        symbol.signature_text,
        "Get-Thing [-Name] <string> [<CommonParameters>]"
    );
}

#[test]
fn exports_all_functions_without_export_calls() {
    let shard = shard(&api(vec![
        file("a.ps1", vec![function("Get-B", 1)]),
        file("b.ps1", vec![function("Get-A", 3)]),
    ]));
    let ids: Vec<&str> = shard.symbols.iter().map(|sym| sym.id.as_str()).collect();
    assert_eq!(ids, ["powershell:Demo:Get-A", "powershell:Demo:Get-B"]);
    assert_eq!(shard.language, "powershell");
    assert_eq!(shard.package, "Demo");
}

#[test]
fn exports_literal_export_module_member_only() {
    let mut func = file(
        "m.psm1",
        vec![function("Get-A", 1), function("Get-Helper", 5)],
    );
    func["exports"] = json!({"kind": "literal", "functions": ["get-a"]});
    let symbol = only(&api(vec![func]));
    assert_eq!(symbol.id, "powershell:Demo:Get-A");
}

#[test]
fn exports_script_scope_function_under_its_bare_name() {
    let mut helper = function("Get-Helper", 5);
    helper["scope"] = json!("script");
    let mut hidden = function("Get-Hidden", 9);
    hidden["scope"] = json!("private");
    let symbol = only(&api(vec![file("m.psm1", vec![helper, hidden])]));
    assert_eq!(symbol.id, "powershell:Demo:Get-Helper");
}

#[test]
fn exports_skip_global_definition_named_by_export_module_member() {
    let mut global = function("Get-Foo", 1);
    global["scope"] = json!("global");
    let mut func = file("m.psm1", vec![global, function("Get-Bar", 5)]);
    func["exports"] = json!({"kind": "literal", "functions": ["Get-Foo", "Get-Bar"]});
    let symbol = only(&api(vec![func]));
    assert_eq!(symbol.id, "powershell:Demo:Get-Bar");
}

#[test]
fn exports_manifest_wildcards_ignore_case() {
    let mut value = api(vec![file(
        "m.psm1",
        vec![
            function("Get-LedgerBalance", 1),
            function("Get-Other", 2),
            function("Remove-Entry", 3),
        ],
    )]);
    value["manifest"] = json!({
        "rel": "m.psd1",
        "root_module": "m.psm1",
        "module_version": "1.0.0",
        "functions_to_export": ["get-ledger*", "Remove-Entry"],
        "aliases_to_export": null
    });
    let ids: Vec<String> = shard(&value)
        .symbols
        .into_iter()
        .map(|sym| sym.id)
        .collect();
    assert_eq!(
        ids,
        [
            "powershell:Demo:Get-LedgerBalance",
            "powershell:Demo:Remove-Entry"
        ]
    );
}

#[test]
fn exports_manifest_star_keeps_every_function() {
    let mut value = api(vec![file("m.psm1", vec![function("Get-A", 1)])]);
    value["manifest"] = json!({"rel": "m.psd1", "functions_to_export": "*"});
    assert_eq!(only(&value).id, "powershell:Demo:Get-A");
}

#[test]
fn exports_reject_undefined_name() {
    let mut func = file("m.psm1", vec![function("Get-A", 1)]);
    func["exports"] = json!({"kind": "literal", "functions": ["Get-A", "Get-Missing"]});
    assert_eq!(
        message(&api(vec![func.clone()])),
        "m.psm1: exports 'Get-Missing' but no source file defines it"
    );
    assert!(matches!(
        error(&api(vec![func])),
        PowershellExtractError::UndefinedExport { rel: _, pattern: _ }
    ));
}

#[test]
fn exports_reject_empty_set() {
    let mut func = file("m.psm1", vec![function("Get-A", 1)]);
    func["exports"] = json!({"kind": "literal", "functions": []});
    assert!(matches!(
        error(&api(vec![func])),
        PowershellExtractError::NoExports
    ));
}

#[test]
fn exports_wildcard_match_rules() {
    assert!(wildcard_match("Get-*", "get-thing"));
    assert!(wildcard_match("G?t-*g", "Get-Thing"));
    assert!(wildcard_match("*", ""));
    assert!(!wildcard_match("Get-*", "Set-Thing"));
    assert!(!wildcard_match("Get", "Get-Thing"));
}

#[test]
fn rejects_dynamic_export() {
    let mut func = file("m.psm1", vec![function("Get-A", 1)]);
    func["exports"] = json!({"kind": "dynamic", "functions": []});
    assert_eq!(
        message(&api(vec![func.clone()])),
        "m.psm1: Export-ModuleMember -Function is not a literal list"
    );
    assert!(matches!(
        error(&api(vec![func])),
        PowershellExtractError::DynamicExport { rel: _ }
    ));
}

#[test]
fn rejects_case_duplicate() {
    let value = api(vec![file(
        "m.psm1",
        vec![function("Get-Thing", 1), function("Get-THING", 2)],
    )]);
    assert_eq!(
        message(&value),
        "m.psm1:2: function 'Get-THING' differs only by case from 'Get-Thing' at m.psm1:1"
    );
    assert!(matches!(
        error(&value),
        PowershellExtractError::DuplicateFunction(duplicate) if duplicate.line == 2
    ));
}

#[test]
fn rejects_binary_root_module() {
    let mut value = api(vec![file("m.psm1", vec![function("Get-A", 1)])]);
    value["manifest"] = json!({"rel": "m.psd1", "root_module": "Bin.DLL"});
    assert_eq!(
        message(&value),
        "m.psd1: RootModule 'Bin.DLL' is a binary module, which is not supported"
    );
}

#[test]
fn rejects_unknown_schema() {
    let mut value = api(vec![file("m.psm1", vec![function("Get-A", 1)])]);
    value["schema"] = json!("dx.powershell.api/2");
    assert_eq!(
        message(&value),
        "API JSON schema 'dx.powershell.api/2' is not supported, expected 'dx.powershell.api/1'"
    );
    let mut extra = api(vec![file("m.psm1", vec![function("Get-A", 1)])]);
    extra["surprise"] = json!(true);
    assert!(message(&extra).contains("unknown field `surprise`"));
    assert!(matches!(error(&extra), PowershellExtractError::ApiShape(_)));
    assert!(matches!(
        error(&value),
        PowershellExtractError::UnsupportedSchema { schema: _ }
    ));
    assert_eq!(message(&json!({"files": []})), "API JSON has no schema");
    assert!(matches!(
        error(&json!({"files": []})),
        PowershellExtractError::NoSchema
    ));
    assert!(matches!(
        convert("{", &settings()),
        Err(PowershellExtractError::MalformedApi(_))
    ));
}

#[test]
fn extensions_sorted_with_aliases_config_and_incomplete() {
    let mut func = function("Add-Entry", 4);
    func["aliases"] = json!(["ae", "addent"]);
    func["params"] = json!([param("Amount", Some("int"), json!([]))]);
    let mut value = api(vec![file("m.psm1", vec![func])]);
    value["manifest"] = json!({
        "rel": "pkg/m.psd1",
        "module_version": "2.1.0",
        "aliases_to_export": ["ae"]
    });
    let symbol = only(&value);
    let keys: Vec<&str> = symbol
        .extensions
        .iter()
        .map(|ext| ext.key.as_str())
        .collect();
    assert_eq!(
        keys,
        [
            "powershell.aliases",
            "powershell.config",
            "powershell.incomplete"
        ]
    );
    assert_eq!(
        extension(&symbol, "powershell.aliases").as_deref(),
        Some("ae")
    );
    assert_eq!(
        extension(&symbol, "powershell.config").as_deref(),
        Some("manifest=pkg/m.psd1;module_version=2.1.0;pwsh=7.5.4;api=dx.powershell.api/1")
    );
}

#[test]
fn extensions_sorted_config_carries_rule_config() {
    let value = api(vec![file("m.psm1", vec![function("Get-A", 1)])]);
    let symbol = convert(
        &value.to_string(),
        &Settings {
            package: "Demo".to_owned(),
            config: "flavor".to_owned(),
        },
    )
    .expect("converts")
    .symbols
    .remove(0);
    assert_eq!(
        extension(&symbol, "powershell.config").as_deref(),
        Some("manifest=;module_version=;pwsh=7.5.4;api=dx.powershell.api/1;config=flavor")
    );
    assert_eq!(extension(&symbol, "powershell.incomplete"), None);
}

#[test]
fn incomplete_names_missing_help() {
    let mut func = function("Get-A", 1);
    func["help"] = Value::Null;
    let symbol = only(&api(vec![file("m.psm1", vec![func])]));
    assert_eq!(
        extension(&symbol, "powershell.incomplete").as_deref(),
        Some("help")
    );
    assert_eq!(symbol.doc_markdown, "");
}

#[test]
fn incomplete_names_undocumented_params_case_insensitively() {
    let mut func = function("Get-A", 1);
    func["help"] = help("", "", json!({"NAME": "The name."}));
    func["params"] = json!([
        param("Name", None, json!([])),
        param("Count", None, json!([])),
        param("Depth", None, json!([])),
    ]);
    let symbol = only(&api(vec![file("m.psm1", vec![func])]));
    assert_eq!(
        extension(&symbol, "powershell.incomplete").as_deref(),
        Some("synopsis;params=Count,Depth")
    );
    assert_eq!(symbol.params[0].doc, "The name.");
    assert_eq!(symbol.params[1].r#type, "Object");
}

#[test]
fn crlf_help_is_normalized() {
    let mut func = function("Get-A", 7);
    func["help"] = json!({
        "synopsis": "Gets A.\r\n\r\n",
        "description": "Line one.\r\nLine two.\r\n",
        "parameters": {},
        "examples": ["Get-A\r\n\r\nGets it.\r\n"],
        "outputs": ["The A.\r\n"],
        "notes": ""
    });
    func["output_types"] = json!(["string"]);
    let symbol = only(&api(vec![file("dir/m.psm1", vec![func])]));
    assert_eq!(symbol.doc_markdown, "Gets A.\n\nLine one.\nLine two.");
    assert_eq!(symbol.examples, ["Get-A\n\nGets it."]);
    let returns = symbol.returns.expect("returns");
    assert_eq!(returns.r#type, "string");
    assert_eq!(returns.doc, "The A.");
    let source = symbol.source.expect("source");
    assert_eq!((source.file.as_str(), source.line), ("dir/m.psm1", 7));
}

#[test]
fn crlf_clean_handles_lone_carriage_returns() {
    assert_eq!(clean("  a\rb\r\n"), "a\nb");
}

#[test]
fn no_output_on_error() {
    let scratch = dx_test_scratch::scratch("powershell_extract_error").unwrap();
    let dir = scratch.path();
    let input = dir.join("api.json");
    let out = dir.join("out.ir.pb");
    let mut func = file("m.psm1", vec![function("Get-A", 1)]);
    func["exports"] = json!({"kind": "dynamic", "functions": []});
    fs::write(&input, api(vec![func]).to_string()).expect("write input");
    let options = Options {
        api: input.to_string_lossy().into_owned(),
        out: out.to_string_lossy().into_owned(),
        package: "Demo".to_owned(),
        config: String::new(),
    };
    assert!(matches!(
        run(&options),
        Err(PowershellExtractError::DynamicExport { rel: _ })
    ));
    assert!(!out.exists());
    let unread = Options {
        api: dir.join("absent.json").to_string_lossy().into_owned(),
        ..options
    };
    let failure = run(&unread).expect_err("missing input");
    assert!(matches!(failure, PowershellExtractError::Io(_)));
    assert!(failure.to_string().starts_with("cannot read "), "{failure}");
}

#[test]
fn no_output_on_error_but_written_on_success() {
    let scratch = dx_test_scratch::scratch("powershell_extract_ok").unwrap();
    let dir = scratch.path();
    let input = dir.join("api.json");
    let out = dir.join("out.ir.pb");
    fs::write(
        &input,
        api(vec![file("m.psm1", vec![function("Get-A", 1)])]).to_string(),
    )
    .expect("write input");
    let options = Options {
        api: input.to_string_lossy().into_owned(),
        out: out.to_string_lossy().into_owned(),
        package: "Demo".to_owned(),
        config: String::new(),
    };
    run(&options).expect("runs");
    let decoded = documentation_ir::decode_shard(&fs::read(&out).expect("read")).expect("decodes");
    assert_eq!(decoded.symbols.len(), 1);
}

#[test]
fn parse_reads_every_flag() {
    let args = |list: &[&str]| {
        list.iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    let options = parse(&args(&[
        "--api",
        "a.json",
        "--out",
        "o.pb",
        "--package",
        "P",
    ]))
    .expect("ok");
    assert_eq!(options.api, "a.json");
    assert_eq!(options.config, "");
    assert!(usage().contains("--api FILE"));
}

#[test]
fn display_name_is_empty_so_the_renderer_derives_it_from_the_id() {
    let symbol = only(&api(vec![file("m.psm1", vec![function("Get-Thing", 3)])]));
    assert_eq!(symbol.display_name, "");
}
