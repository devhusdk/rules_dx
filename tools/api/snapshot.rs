extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::error::Error;
use std::env::{self, VarError};

use dx_module_bazel::{Call, ModuleFile, Value as Arg};
use dx_plan::args::{help_environment, help_surface};
use prost::Message as _;
use serde::Deserialize;
use serde_json::{Value, json};
use stardoc_output_proto::stardoc_output::{
    AttributeInfo, FunctionParamInfo, FunctionParamRole, ModuleExtensionInfo, ModuleInfo,
    ProviderInfo, StarlarkFunctionInfo,
};

pub(crate) const FILES: [&str; 3] = ["cli.json", "labels.txt", "starlark.json"];

const FLAG_RULES: [&str; 5] = [
    "alias",
    "bool_flag",
    "label_flag",
    "string_flag",
    "string_list_flag",
];

const QUALITY_TOOL_FLAG: &str = "quality_tool_flag";

const CONFIG_BUILD: &str = include_str!("../../config/BUILD.bazel");

const TOOL_DEFAULTS_BZL: &str = include_str!("../../config/tool_defaults.bzl");

const CONFIG_FLAGS_BZL: &str = include_str!("../../config/config_flags.bzl");

const PUBLIC: &str = "//visibility:public";

const PUBLIC_CONSTANT: &str = "VIS_PUBLIC";

pub(crate) struct Builds {
    pub(crate) commands: Vec<(String, String)>,
    pub(crate) langs: Vec<(String, String)>,
    pub(crate) packages: Vec<(String, String)>,
}

type Forwards = BTreeMap<String, BTreeSet<String>>;

#[derive(Deserialize)]
struct Forward {
    attrs: BTreeSet<String>,
    function: String,
    kind: String,
}

pub(crate) fn render(
    builds: &Builds,
    starlark: &[Vec<u8>],
    forwards: &str,
) -> Result<BTreeMap<&'static str, String>, Box<dyn Error>> {
    let mut labels = labels_txt(CONFIG_BUILD)?;
    labels.push_str(&target_labels_txt(builds)?);
    labels.push_str(&hub_labels_txt(dx_families::hubs()));
    Ok(BTreeMap::from([
        (FILES[0], cli_json()?),
        (FILES[1], labels),
        (FILES[2], starlark_json(starlark, forwards)?),
    ]))
}

fn starlark_json(encoded: &[Vec<u8>], forwards_text: &str) -> Result<String, Box<dyn Error>> {
    let modules = encoded
        .iter()
        .map(|bytes| ModuleInfo::decode(bytes.as_slice()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut forwards = forwards_by_function(forwards_text)?;
    check_generators(&modules, &forwards)?;
    let entries = modules
        .iter()
        .map(|module| (module.file.clone(), module_json(module, &mut forwards)))
        .collect();
    let mut text = serde_json::to_string_pretty(&sorted_by_name(entries))?;
    text.push('\n');
    Ok(text)
}

fn check_generators(
    modules: &[ModuleInfo],
    forwards: &BTreeMap<String, Forwards>,
) -> Result<(), Box<dyn Error>> {
    let mut kwargs_modules: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut public_functions: BTreeSet<&str> = BTreeSet::new();
    for module in modules {
        for function in &module.func_info {
            let _inserted: bool = public_functions.insert(declared_name(function));
            if has_kwargs(&function.parameter) {
                kwargs_modules
                    .entry(declared_name(function))
                    .or_default()
                    .push(module.file.as_str());
            }
        }
    }
    for name in forwards.keys() {
        let files: &[&str] = kwargs_modules
            .get(name.as_str())
            .map(Vec::as_slice)
            .unwrap_or_default();
        if files.len() == 1 {
            continue;
        }
        if files.is_empty() {
            if public_functions.contains(name.as_str()) {
                continue;
            }
            return Err(format!(
                "generator_function {name} names no public function with a **kwargs param"
            )
            .into());
        }
        return Err(format!(
            "generator_function {name} names a public function in {}",
            files.join(", ")
        )
        .into());
    }
    Ok(())
}

fn module_json(module: &ModuleInfo, forwards: &mut BTreeMap<String, Forwards>) -> Value {
    let rules = module
        .rule_info
        .iter()
        .map(|rule| {
            (
                rule.rule_name.clone(),
                json!({
                    "name": rule.rule_name,
                    "executable": rule.executable,
                    "test": rule.test,
                    "attrs": attrs_json(&rule.attribute),
                }),
            )
        })
        .collect();
    let macros = module
        .macro_info
        .iter()
        .map(|item| {
            (
                item.macro_name.clone(),
                json!({ "name": item.macro_name, "attrs": attrs_json(&item.attribute) }),
            )
        })
        .collect();
    let functions = module
        .func_info
        .iter()
        .map(|function| function_json(function, forwards))
        .collect();
    let providers = module.provider_info.iter().map(provider_json).collect();
    let aspects = module
        .aspect_info
        .iter()
        .map(|aspect| {
            (
                aspect.aspect_name.clone(),
                json!({ "name": aspect.aspect_name, "attrs": attrs_json(&aspect.attribute) }),
            )
        })
        .collect();
    let extensions = module
        .module_extension_info
        .iter()
        .map(extension_json)
        .collect();
    let repository_rules = module
        .repository_rule_info
        .iter()
        .map(|rule| {
            (
                rule.rule_name.clone(),
                json!({ "name": rule.rule_name, "attrs": attrs_json(&rule.attribute) }),
            )
        })
        .collect();
    json!({
        "load": module.file,
        "rules": sorted_by_name(rules),
        "macros": sorted_by_name(macros),
        "functions": sorted_by_name(functions),
        "providers": sorted_by_name(providers),
        "aspects": sorted_by_name(aspects),
        "extensions": sorted_by_name(extensions),
        "repository_rules": sorted_by_name(repository_rules),
    })
}

fn provider_json(provider: &ProviderInfo) -> (String, Value) {
    let mut fields: Vec<&str> = provider
        .field_info
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    fields.sort_unstable();
    (
        provider.provider_name.clone(),
        json!({ "name": provider.provider_name, "fields": fields }),
    )
}

fn extension_json(extension: &ModuleExtensionInfo) -> (String, Value) {
    let tag_classes = sorted_by_name(
        extension
            .tag_class
            .iter()
            .map(|tag| {
                (
                    tag.tag_name.clone(),
                    json!({ "name": tag.tag_name, "attrs": attrs_json(&tag.attribute) }),
                )
            })
            .collect(),
    );
    (
        extension.extension_name.clone(),
        json!({ "name": extension.extension_name, "tag_classes": tag_classes }),
    )
}

fn function_json(
    function: &StarlarkFunctionInfo,
    forwards: &mut BTreeMap<String, Forwards>,
) -> (String, Value) {
    let mut entry = serde_json::Map::new();
    let _name: Option<Value> = entry.insert("name".to_owned(), json!(function.function_name));
    let _params: Option<Value> =
        entry.insert("params".to_owned(), json!(params_json(&function.parameter)));
    if has_kwargs(&function.parameter) {
        let kinds = forwards.remove(declared_name(function)).unwrap_or_default();
        let _forwards: Option<Value> = entry.insert(
            "forwards".to_owned(),
            kinds
                .into_iter()
                .map(|(kind, attrs)| json!({ "kind": kind, "attrs": attrs }))
                .collect(),
        );
    }
    (function.function_name.clone(), Value::Object(entry))
}

fn declared_name(function: &StarlarkFunctionInfo) -> &str {
    function
        .origin_key
        .as_ref()
        .map(|origin| origin.name.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(function.function_name.as_str())
}

fn has_kwargs(params: &[FunctionParamInfo]) -> bool {
    params
        .iter()
        .any(|param| param.role() == FunctionParamRole::ParamRoleKwargs)
}

fn forwards_by_function(forwards_json: &str) -> Result<BTreeMap<String, Forwards>, Box<dyn Error>> {
    let records: Vec<Forward> = serde_json::from_str(forwards_json)?;
    let mut forwards: BTreeMap<String, Forwards> = BTreeMap::new();
    for record in records {
        forwards
            .entry(record.function)
            .or_default()
            .entry(record.kind)
            .or_default()
            .extend(record.attrs);
    }
    Ok(forwards)
}

fn sorted_by_name(mut items: Vec<(String, Value)>) -> Vec<Value> {
    items.sort_by(|left, right| left.0.cmp(&right.0));
    items.into_iter().map(|(_, value)| value).collect()
}

fn attrs_json(attrs: &[AttributeInfo]) -> Vec<Value> {
    sorted_by_name(
        attrs
            .iter()
            .filter(|attr| !attr.natively_defined)
            .map(|attr| {
                (
                    attr.name.clone(),
                    json!({
                        "name": attr.name,
                        "type": attr.r#type().as_str_name(),
                        "default": attr.default_value,
                        "mandatory": attr.mandatory,
                    }),
                )
            })
            .collect(),
    )
}

fn params_json(params: &[FunctionParamInfo]) -> Vec<Value> {
    params
        .iter()
        .map(|param| {
            json!({
                "name": param.name,
                "default": param.default_value,
                "mandatory": param.mandatory,
            })
        })
        .collect()
}

pub(crate) fn lang_build_paths() -> Result<Vec<String>, VarError> {
    build_paths("DX_API_LANG_BUILDS")
}

pub(crate) fn command_build_paths() -> Result<Vec<String>, VarError> {
    build_paths("DX_API_COMMAND_BUILDS")
}

pub(crate) fn package_build_paths() -> Result<Vec<String>, VarError> {
    build_paths("DX_API_PACKAGE_BUILDS")
}

fn build_paths(var: &str) -> Result<Vec<String>, VarError> {
    Ok(env::var(var)?
        .split_whitespace()
        .map(str::to_owned)
        .collect())
}

pub(crate) fn package_of(path: &str) -> Result<String, String> {
    if path.strip_prefix("./").unwrap_or(path) == "BUILD.bazel" {
        return Ok(String::new());
    }
    path.strip_suffix("/BUILD.bazel")
        .map(str::to_owned)
        .ok_or_else(|| format!("{path} is not a package BUILD.bazel"))
}

fn target_labels_txt(builds: &Builds) -> Result<String, Box<dyn Error>> {
    let mut rows = Vec::new();
    for entry in builds.langs.iter().chain(&builds.commands) {
        let (package, build) = (&entry.0, &entry.1);
        rows.extend(public_targets(package, build, |rule| !runnable(rule))?);
    }
    for entry in &builds.packages {
        let (package, build) = (&entry.0, &entry.1);
        rows.extend(
            public_targets(package, build, runnable)?
                .into_iter()
                .map(|row| row.replacen(' ', " runnable ", 1)),
        );
    }
    rows.sort();
    Ok(lines(&rows))
}

fn lines(rows: &[String]) -> String {
    let mut text = String::new();
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    text
}

fn runnable(rule: &str) -> bool {
    (rule.ends_with("_binary") && rule != "run_binary")
        || matches!(rule, "write_source_files" | "write_source_file")
}

fn public_targets(
    package: &str,
    build: &str,
    keep: impl Fn(&str) -> bool,
) -> Result<Vec<String>, String> {
    let file = ModuleFile::parse_build(build)
        .map_err(|error| format!("//{package}:BUILD.bazel: {error}"))?;
    let calls = file.calls();
    let default_public = calls
        .iter()
        .filter(|call| call.name == "package")
        .any(|call| call.arg("default_visibility").is_some_and(lists_public));
    Ok(calls
        .iter()
        .filter(|call| keep(&call.name))
        .filter(|call| call.arg("visibility").map_or(default_public, lists_public))
        .filter_map(|call| {
            let name = call.str("name")?;
            if call.name.ends_with("_flag") {
                return Some(flag_row(package, name, call));
            }
            Some(format!("//{package}:{name} {}", call.name))
        })
        .collect())
}

fn hub_labels_txt(hubs: &[dx_families::Hub]) -> String {
    let mut rows: Vec<String> = hubs
        .iter()
        .map(|hub| format!("@{} hub {}%{}\n", hub.hub, hub.extension, hub.ecosystem))
        .collect();
    rows.sort();
    rows.concat()
}

fn lists_public(visibility: &Arg) -> bool {
    match *visibility {
        Arg::Ident(ref name) => name == PUBLIC_CONSTANT,
        Arg::List(ref items) => items
            .iter()
            .any(|item| matches!(*item, Arg::Str(ref text) if text.value == PUBLIC)),
        Arg::Str(_) | Arg::Dict(_) | Arg::Computed { .. } => false,
    }
}

fn labels_txt(build: &str) -> Result<String, dx_module_bazel::ModuleError> {
    let file = ModuleFile::parse_build_resolving(build, &|label| match label {
        ":tool_defaults.bzl" | "//config:tool_defaults.bzl" => Some(TOOL_DEFAULTS_BZL.to_owned()),
        ":config_flags.bzl" | "//config:config_flags.bzl" => Some(CONFIG_FLAGS_BZL.to_owned()),
        _ => None,
    })?;
    let mut rows: Vec<String> = file
        .calls()
        .iter()
        .filter(|call| FLAG_RULES.contains(&call.name.as_str()) || call.name == QUALITY_TOOL_FLAG)
        .filter_map(|call| Some(flag_row("config", call.str("name")?, call)))
        .collect();
    rows.sort();
    Ok(lines(&rows))
}

fn flag_row(package: &str, name: &str, call: &Call) -> String {
    let (kind, default_arg) = if call.name == QUALITY_TOOL_FLAG {
        ("label_flag", "binary")
    } else {
        (call.name.as_str(), "build_setting_default")
    };
    let default = call
        .arg(default_arg)
        .or_else(|| call.arg("actual"))
        .map_or_else(String::new, |value| {
            // Quoted so the page reader takes the whole note as the default.
            if matches!(*value, Arg::Computed { .. }) {
                format!("{:?}", literal(value))
            } else {
                literal(value)
            }
        });
    let mut row = format!("//{package}:{name} {kind} {default}");
    if let Some(values) = call.arg("values")
        && matches!(*values, Arg::List(_))
    {
        row.push(' ');
        row.push_str(&literal(values));
    }
    row
}

fn literal(value: &Arg) -> String {
    match *value {
        Arg::Str(ref text) => format!("{:?}", text.value),
        Arg::Ident(ref name) => name.clone(),
        Arg::List(ref items) => format!(
            "[{}]",
            items.iter().map(literal).collect::<Vec<_>>().join(", ")
        ),
        Arg::Dict(ref entries) => format!(
            "{{{}}}",
            entries
                .iter()
                .map(|entry| format!("{}: {}", literal(&entry.0), literal(&entry.1)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Arg::Computed { line } => format!("<computed at line {line}>"),
    }
}

fn cli_json() -> Result<String, serde_json::Error> {
    let commands: Vec<Value> = help_surface()
        .into_iter()
        .map(|entry| {
            let flags: Vec<Value> = entry
                .flags
                .into_iter()
                .map(|flag| {
                    json!({
                        "name": flag.name,
                        "aliases": flag.aliases,
                        "values": flag.values,
                        "defaults": flag.defaults,
                    })
                })
                .collect();
            let positionals: Vec<Value> = entry
                .positionals
                .into_iter()
                .map(|positional| {
                    json!({
                        "name": positional.name,
                        "required": positional.required,
                        "multiple": positional.multiple,
                        "values": positional.values,
                        "defaults": positional.defaults,
                    })
                })
                .collect();
            let mut command = vec!["dx".to_owned()];
            command.extend(entry.path);
            json!({
                "command": command.join(" "),
                "flags": flags,
                "positionals": positionals,
                "exit_codes": entry.exit_codes,
            })
        })
        .collect();
    let environment: Vec<Value> = help_environment()
        .into_iter()
        .map(|env| {
            json!({
                "name": env.name,
                "shape": env.shape,
                "default_for": env.default_for,
            })
        })
        .collect();
    let mut text =
        serde_json::to_string_pretty(&json!({ "commands": commands, "environment": environment }))?;
    text.push('\n');
    Ok(text)
}

pub(crate) fn schemas_txt() -> String {
    format!(
        "events.schema.json {}.{}\ndx.schema.json {}.{}\n",
        dx_output::SCHEMA_MAJOR,
        dx_output::SCHEMA_MINOR,
        dx_config::conventions::CURRENT_SCHEMA_VERSION,
        dx_config::conventions::SCHEMA_MINOR
    )
}

#[cfg(test)]
mod tests {
    use prost::Message as _;
    use stardoc_output_proto::stardoc_output::{
        AttributeInfo, AttributeType, FunctionParamInfo, FunctionParamRole, MacroInfo,
        ModuleExtensionInfo, ModuleExtensionTagClassInfo, ModuleInfo, OriginKey, ProviderFieldInfo,
        ProviderInfo, RuleInfo, StarlarkFunctionInfo,
    };

    use super::{
        Builds, FILES, hub_labels_txt, labels_txt, package_of, render, schemas_txt, starlark_json,
        target_labels_txt,
    };

    fn attr(name: &str, default: &str, doc: &str) -> AttributeInfo {
        AttributeInfo {
            name: name.to_owned(),
            doc_string: doc.to_owned(),
            r#type: AttributeType::String.into(),
            default_value: default.to_owned(),
            ..AttributeInfo::default()
        }
    }

    fn module(default: &str, doc: &str) -> Vec<u8> {
        ModuleInfo {
            file: "@rules_dx//demo:defs.bzl".to_owned(),
            module_docstring: doc.to_owned(),
            rule_info: vec![RuleInfo {
                rule_name: "demo_binary".to_owned(),
                doc_string: doc.to_owned(),
                executable: true,
                attribute: vec![
                    attr("srcs", default, doc),
                    AttributeInfo {
                        natively_defined: true,
                        ..attr("tags", "[]", doc)
                    },
                ],
                ..RuleInfo::default()
            }],
            macro_info: vec![MacroInfo {
                macro_name: "demo_macro".to_owned(),
                doc_string: doc.to_owned(),
                attribute: vec![attr("mode", "\"fast\"", doc)],
                ..MacroInfo::default()
            }],
            func_info: vec![StarlarkFunctionInfo {
                function_name: "demo_test".to_owned(),
                doc_string: doc.to_owned(),
                parameter: vec![
                    FunctionParamInfo {
                        name: "name".to_owned(),
                        doc_string: doc.to_owned(),
                        mandatory: true,
                        ..FunctionParamInfo::default()
                    },
                    FunctionParamInfo {
                        name: "args".to_owned(),
                        doc_string: doc.to_owned(),
                        default_value: "[]".to_owned(),
                        ..FunctionParamInfo::default()
                    },
                    FunctionParamInfo {
                        name: "kwargs".to_owned(),
                        doc_string: doc.to_owned(),
                        role: FunctionParamRole::ParamRoleKwargs.into(),
                        ..FunctionParamInfo::default()
                    },
                ],
                ..StarlarkFunctionInfo::default()
            }],
            provider_info: vec![ProviderInfo {
                provider_name: "DemoInfo".to_owned(),
                doc_string: doc.to_owned(),
                field_info: vec![
                    ProviderFieldInfo {
                        name: "outputs".to_owned(),
                        doc_string: doc.to_owned(),
                    },
                    ProviderFieldInfo {
                        name: "inputs".to_owned(),
                        doc_string: doc.to_owned(),
                    },
                ],
                ..ProviderInfo::default()
            }],
            module_extension_info: vec![ModuleExtensionInfo {
                extension_name: "demo".to_owned(),
                doc_string: doc.to_owned(),
                tag_class: vec![ModuleExtensionTagClassInfo {
                    tag_name: "toolchain".to_owned(),
                    doc_string: doc.to_owned(),
                    attribute: vec![attr("version", default, doc)],
                }],
                ..ModuleExtensionInfo::default()
            }],
            ..ModuleInfo::default()
        }
        .encode_to_vec()
    }

    #[test]
    fn starlark_json_keeps_signatures_and_drops_docs() {
        let text = starlark_json(&[module("[]", "Old docs.")], "[]").expect("module decodes");
        assert_eq!(
            text,
            starlark_json(&[module("[]", "New docs.")], "[]").expect("module decodes")
        );
        assert_ne!(
            text,
            starlark_json(&[module("[\"a.txt\"]", "Old docs.")], "[]").expect("module decodes")
        );
        let json: serde_json::Value = serde_json::from_str(&text).expect("starlark.json parses");
        let entry = &json[0];
        assert_eq!(entry["load"], "@rules_dx//demo:defs.bzl");
        assert_eq!(
            entry["rules"][0],
            serde_json::json!({
                "name": "demo_binary",
                "executable": true,
                "test": false,
                "attrs": [{"name": "srcs", "type": "STRING", "default": "[]", "mandatory": false}],
            })
        );
        assert_eq!(entry["macros"][0]["attrs"][0]["default"], "\"fast\"");
        assert_eq!(entry["functions"][0]["params"][0]["name"], "name");
        assert_eq!(entry["functions"][0]["params"][1]["default"], "[]");
        assert_eq!(entry["functions"][0]["forwards"], serde_json::json!([]));
        assert_eq!(
            entry["providers"][0]["fields"],
            serde_json::json!(["inputs", "outputs"])
        );
        assert_eq!(
            entry["extensions"][0]["tag_classes"][0]["attrs"][0]["name"],
            "version"
        );
        assert!(!text.contains("docs"), "{text}");
    }

    fn target(function: &str, kind: &str, attr: &str) -> serde_json::Value {
        serde_json::json!({
            "label": "//pkg:lib",
            "kind": kind,
            "function": function,
            "attrs": [attr, "srcs"],
        })
    }

    fn forwards(targets: &[serde_json::Value]) -> String {
        serde_json::Value::Array(targets.to_vec()).to_string()
    }

    #[test]
    fn forwards_record_each_kind_and_its_set_attrs() {
        let output = forwards(&[
            target("demo_test", "rust_test", "edition"),
            target("demo_test", "rust_library", "edition"),
        ]);
        let text = starlark_json(&[module("[]", "Docs.")], &output).expect("module decodes");
        let json: serde_json::Value = serde_json::from_str(&text).expect("starlark.json parses");
        assert_eq!(
            json[0]["functions"][0]["forwards"],
            serde_json::json!([
                {"kind": "rust_library", "attrs": ["edition", "srcs"]},
                {"kind": "rust_test", "attrs": ["edition", "srcs"]},
            ])
        );
        let changed = forwards(&[target("demo_test", "rust_test", "crate_name")]);
        assert_ne!(
            text,
            starlark_json(&[module("[]", "Docs.")], &changed).expect("module decodes")
        );
    }

    #[test]
    fn forwards_json_must_be_a_list_of_records() {
        let _refusal = starlark_json(&[module("[]", "Docs.")], r#"[{"kind": "rust_test"}]"#)
            .expect_err("the record has no function");
    }

    #[test]
    fn a_generator_function_without_a_public_macro_is_an_error() {
        let error = starlark_json(
            &[module("[]", "Docs.")],
            &forwards(&[target("hidden_macro", "rust_test", "edition")]),
        )
        .expect_err("hidden_macro is not public");
        assert!(error.to_string().contains("hidden_macro"), "{error}");
        let duplicate = starlark_json(
            &[module("[]", "Docs."), module("[]", "Docs.")],
            &forwards(&[target("demo_test", "rust_test", "edition")]),
        )
        .expect_err("demo_test is in two modules");
        assert!(duplicate.to_string().contains("demo_test"), "{duplicate}");
    }

    #[test]
    fn a_generator_function_without_kwargs_is_skipped() {
        let mut info =
            ModuleInfo::decode(module("[]", "Docs.").as_slice()).expect("module decodes");
        for function in &mut info.func_info {
            function
                .parameter
                .retain(|param| param.role() != FunctionParamRole::ParamRoleKwargs);
        }
        let text = starlark_json(
            &[info.encode_to_vec()],
            &forwards(&[target("demo_test", "rust_test", "edition")]),
        )
        .expect("demo_test is public");
        let json: serde_json::Value = serde_json::from_str(&text).expect("starlark.json parses");
        assert_eq!(json[0]["functions"][0]["name"], "demo_test");
        assert!(json[0]["functions"][0].get("forwards").is_none(), "{text}");
    }

    #[test]
    fn an_aliased_macro_takes_the_forwards_of_its_declared_name() {
        let mut info =
            ModuleInfo::decode(module("[]", "Docs.").as_slice()).expect("module decodes");
        for function in &mut info.func_info {
            function.origin_key = Some(OriginKey {
                name: "upstream_test".to_owned(),
                file: "@upstream//:defs.bzl".to_owned(),
            });
        }
        let text = starlark_json(
            &[info.encode_to_vec()],
            &forwards(&[target("upstream_test", "rust_test", "edition")]),
        )
        .expect("upstream_test is the declared name of demo_test");
        let json: serde_json::Value = serde_json::from_str(&text).expect("starlark.json parses");
        assert_eq!(json[0]["functions"][0]["name"], "demo_test");
        assert_eq!(
            json[0]["functions"][0]["forwards"],
            serde_json::json!([{"kind": "rust_test", "attrs": ["edition", "srcs"]}])
        );
        let _refusal = starlark_json(
            &[info.encode_to_vec()],
            &forwards(&[target("demo_test", "rust_test", "edition")]),
        )
        .expect_err("demo_test is not a declared name");
    }

    #[test]
    fn labels_list_each_flag_with_its_default_and_values() {
        let build = r#"
load("@bazel_skylib//rules:common_settings.bzl", "bool_flag", "string_flag")

bool_flag(name = "strict", build_setting_default = True)

string_flag(name = "mode", build_setting_default = "fast", values = ["fast", "full"])

alias(name = "clippy_flag", actual = "@rules_rust//rust/settings:clippy_flag")

quality_tool_flag(name = "tool_ruff", binary = "@dx_tools//:ruff")

filegroup(name = "not_a_flag")
"#;
        assert_eq!(
            labels_txt(build).expect("BUILD parses"),
            concat!(
                "//config:clippy_flag alias \"@rules_rust//rust/settings:clippy_flag\"\n",
                "//config:mode string_flag \"fast\" [\"fast\", \"full\"]\n",
                "//config:strict bool_flag True\n",
                "//config:tool_ruff label_flag \"@dx_tools//:ruff\"\n",
            )
        );
    }

    #[test]
    fn labels_quote_a_computed_default() {
        let build = "alias(name = \"gate\", actual = \":a\" if cond else \":b\")\n";
        assert_eq!(
            labels_txt(build).expect("BUILD parses"),
            "//config:gate alias \"<computed at line 1>\"\n"
        );
    }

    #[test]
    fn labels_list_every_public_language_target_and_flag() {
        let open = r#"
package(default_visibility = ["//visibility:public"])

toolchain_type(name = "toolchain_type")

platform(name = "windows_arm64", constraint_values = ["@platforms//os:windows"])

filegroup(name = "srcs", visibility = ["//:__subpackages__"])

alias(name = "runtime", actual = "//open/private:runtime")

string_flag(name = "mode", build_setting_default = "fast", values = ["fast", "slow"])

string_flag(name = "compiler", build_setting_default = "llvm", values = sorted(COMPILERS))

config_setting(name = "is_fast", flag_values = {":mode": "fast"})
"#;
        let closed = r#"
package(default_visibility = ["//:__subpackages__"])

toolchain_type(name = "toolchain_type", visibility = ["//visibility:public"])

toolchain_type(name = "internal_toolchain_type")

platform(name = "hidden", visibility = ["//visibility:private"])
"#;
        let builds = Builds {
            langs: vec![
                ("open".to_owned(), open.to_owned()),
                ("closed".to_owned(), closed.to_owned()),
            ],
            commands: Vec::new(),
            packages: Vec::new(),
        };
        assert_eq!(
            target_labels_txt(&builds).expect("BUILD files parse"),
            concat!(
                "//closed:toolchain_type toolchain_type\n",
                "//open:compiler string_flag \"llvm\"\n",
                "//open:is_fast config_setting\n",
                "//open:mode string_flag \"fast\" [\"fast\", \"slow\"]\n",
                "//open:runtime alias\n",
                "//open:toolchain_type toolchain_type\n",
                "//open:windows_arm64 platform\n",
            )
        );
    }

    #[test]
    fn labels_list_public_binaries_and_command_targets() {
        let lang = r#"
package(default_visibility = ["//:__subpackages__"])

rust_binary(name = "tool", visibility = ["//visibility:public"])

run_binary(name = "generated", visibility = ["//visibility:public"])

rust_library(name = "lib", visibility = ["//visibility:public"])
"#;
        let root = r#"
package(default_visibility = ["//:__subpackages__"])

alias(name = "dx", actual = "//cli:dx", visibility = ["//visibility:public"])

filegroup(name = "module_srcs")

exports_files(["BUILD.bazel"])
"#;
        let constant = r#"
load("//tools/visibility:visibility.bzl", "VIS_PUBLIC")

package(default_visibility = VIS_PUBLIC)

rust_binary(name = "runnable")
"#;
        let private = r#"
package(default_visibility = ["//visibility:private"])

rust_binary(name = "maintainer")

alias(name = "shortcut", actual = ":maintainer")
"#;
        let root_package = package_of("BUILD.bazel").expect("root BUILD");
        let builds = Builds {
            langs: vec![("lang".to_owned(), lang.to_owned())],
            commands: vec![
                (root_package.clone(), root.to_owned()),
                ("cmd".to_owned(), constant.to_owned()),
                ("cmd/private".to_owned(), private.to_owned()),
            ],
            packages: vec![
                ("lang".to_owned(), lang.to_owned()),
                (root_package, root.to_owned()),
                ("cmd".to_owned(), constant.to_owned()),
            ],
        };
        assert_eq!(
            target_labels_txt(&builds).expect("BUILD files parse"),
            concat!(
                "//:dx alias\n",
                "//cmd:runnable runnable rust_binary\n",
                "//lang:generated run_binary\n",
                "//lang:lib rust_library\n",
                "//lang:tool runnable rust_binary\n",
            )
        );
    }

    #[test]
    fn labels_list_public_runnable_targets_of_every_package() {
        let deploy = r#"
load("//tools/visibility:visibility.bzl", "VIS_PUBLIC")

native_binary(name = "bootstrap_offline", src = ":bootstrap", visibility = VIS_PUBLIC)

py_binary(name = "release", srcs = ["release.py"], visibility = ["//visibility:public"])

rust_binary(name = "maintainer")

write_source_files(name = "update_docs", files = {"a": "b"}, visibility = ["//visibility:public"])

write_source_files(name = "update_private", files = {"a": "b"}, visibility = ["//visibility:private"])

run_binary(name = "generated", tool = ":maintainer", visibility = ["//visibility:public"])

filegroup(name = "srcs", visibility = ["//visibility:public"])
"#;
        let builds = Builds {
            langs: Vec::new(),
            commands: Vec::new(),
            packages: vec![("deploy".to_owned(), deploy.to_owned())],
        };
        assert_eq!(
            target_labels_txt(&builds).expect("BUILD files parse"),
            concat!(
                "//deploy:bootstrap_offline runnable native_binary\n",
                "//deploy:release runnable py_binary\n",
                "//deploy:update_docs runnable write_source_files\n",
            )
        );
    }

    #[test]
    fn the_root_build_is_the_empty_package() {
        assert_eq!(package_of("BUILD.bazel").expect("root BUILD"), "");
        assert_eq!(package_of("./BUILD.bazel").expect("root BUILD"), "");
        assert_eq!(
            package_of("dx/launch/BUILD.bazel").expect("package BUILD"),
            "dx/launch"
        );
        assert_eq!(
            package_of("dx/README.md"),
            Err("dx/README.md is not a package BUILD.bazel".to_owned())
        );
    }

    #[test]
    fn labels_list_each_hub_with_its_extension() {
        let hub = |hub: &str, extension: &str, ecosystem: &str| {
            let mut made = dx_families::Hub::default();
            made.ecosystem = ecosystem.to_owned();
            made.extension = extension.to_owned();
            made.hub = hub.to_owned();
            made
        };
        let hubs = [
            hub("pypi", "@rules_dx//python:extensions.bzl", "uv"),
            hub("crates", "@rules_dx//rust:extensions.bzl", "cargo"),
        ];
        assert_eq!(
            hub_labels_txt(&hubs),
            concat!(
                "@crates hub @rules_dx//rust:extensions.bzl%cargo\n",
                "@pypi hub @rules_dx//python:extensions.bzl%uv\n",
            )
        );
    }

    #[test]
    fn the_snapshot_covers_every_file_and_flag_detail() {
        let msix = "package(default_visibility = [\"//visibility:public\"])\ntoolchain_type(name = \"toolchain_type\")\n";
        let root =
            "alias(name = \"dx\", actual = \"//cli:dx\", visibility = [\"//visibility:public\"])\n";
        let files = render(
            &Builds {
                langs: vec![("msix".to_owned(), msix.to_owned())],
                commands: vec![(String::new(), root.to_owned())],
                packages: Vec::new(),
            },
            &[module("[]", "Docs.")],
            "[]",
        )
        .expect("snapshot renders");
        assert_eq!(files.keys().copied().collect::<Vec<_>>(), {
            let mut names = FILES.to_vec();
            names.sort_unstable();
            names
        });
        let cli: serde_json::Value =
            serde_json::from_str(&files["cli.json"]).expect("cli.json parses");
        let commands = cli["commands"].as_array().expect("commands list");
        assert_eq!(commands[0]["command"], "dx");
        assert!(
            commands
                .iter()
                .any(|command| command["command"] == "dx test"),
            "{cli}"
        );
        let test = commands
            .iter()
            .find(|command| command["command"] == "dx test")
            .expect("dx test entry");
        assert!(test["positionals"].as_array().is_some(), "{test}");
        let environment = cli["environment"].as_array().expect("environment list");
        assert!(
            environment
                .iter()
                .any(|env| env["name"] == "DX_OUTPUT" && env["default_for"] == "--output"),
            "{cli}"
        );
        assert!(
            environment
                .iter()
                .any(|env| env["name"] == "NO_COLOR" && env["default_for"].is_null()),
            "{cli}"
        );
        assert!(schemas_txt().starts_with("events.schema.json "));
        assert!(
            files["starlark.json"].contains("\"load\": \"@rules_dx//demo:defs.bzl\""),
            "{}",
            files["starlark.json"]
        );
        assert!(
            files["labels.txt"]
                .lines()
                .any(|line| line.starts_with("//config:workspace label_flag ")),
            "{}",
            files["labels.txt"]
        );
        assert!(
            files["labels.txt"].contains("\n//:dx alias\n//msix:toolchain_type toolchain_type\n"),
            "{}",
            files["labels.txt"]
        );
        assert!(
            files["labels.txt"].ends_with("@zig hub @rules_dx//zig:extensions.bzl%zig\n"),
            "{}",
            files["labels.txt"]
        );
    }
}
