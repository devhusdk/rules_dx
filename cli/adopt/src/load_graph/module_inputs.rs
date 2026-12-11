use alloc::collections::BTreeMap;
use dx_error::DxError;
use dx_module_bazel::{Call, ModuleFile, Value};
use std::path::Path;

use super::labels::{is_main_label, label_path};
use super::module_roots::module_roots;

/// Module input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInput {
    /// Extension.
    pub extension: Option<(String, String)>,
    /// Hub.
    pub hub: Option<String>,
    /// Path.
    pub path: String,
    /// Tag.
    pub tag: String,
}

/// Module inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInputs {
    /// Complete.
    pub complete: bool,
    /// Files.
    pub files: Vec<ModuleInput>,
}

pub(super) const UNSCANNED_CALLS: &[&str] = &[
    "module",
    "bazel_dep",
    "use_extension",
    "use_repo_rule",
    "use_repo",
    "inject_repo",
    "override_repo",
    "register_toolchains",
    "register_execution_platforms",
    "include",
];

/// Module inputs.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn module_inputs(workspace: &Path) -> Result<ModuleInputs, DxError> {
    module_roots(workspace).map(|roots| roots.inputs)
}

pub(super) fn scan_inputs(
    file: &ModuleFile,
    package: &str,
    names: &[String],
    inputs: &mut ModuleInputs,
) {
    let mut extensions: BTreeMap<&str, (String, String)> = BTreeMap::new();
    let mut rules: BTreeMap<&str, (String, String)> = BTreeMap::new();
    for call in file.calls() {
        let Some(binding) = call.binding.as_deref() else {
            continue;
        };
        let (bindings, file_key, name_key) = match call.name.as_str() {
            "use_extension" => (&mut extensions, "extension_bzl_file", "extension_name"),
            "use_repo_rule" => (&mut rules, "repo_rule_bzl_file", "repo_rule_name"),
            _ => continue,
        };
        let bzl = binding_arg(call, 0, file_key).unwrap_or_default();
        let name = binding_arg(call, 1, name_key).unwrap_or_default();
        let _inserted = bindings.insert(binding, (bzl, name));
    }
    for call in file.calls() {
        if UNSCANNED_CALLS.contains(&call.name.as_str()) {
            continue;
        }
        let (extension, tag) = if let Some(rule) = rules.get(call.name.as_str()) {
            (Some(rule.clone()), call.name.clone())
        } else if let Some((binding, tag)) = call.name.split_once('.') {
            match extensions.get(binding) {
                Some(extension) => (Some(extension.clone()), tag.to_owned()),
                None => continue,
            }
        } else if call.name.ends_with("_override") {
            (None, call.name.clone())
        } else {
            continue;
        };
        if call.unpacked {
            inputs.complete = false;
        }
        let mut labels = Vec::new();
        for value in call
            .positional
            .iter()
            .chain(call.named.iter().map(|entry| &entry.1))
        {
            value_labels(value, &mut labels, &mut inputs.complete);
        }
        let hub = call
            .str("hub_name")
            .or_else(|| call.str("name"))
            .map(str::to_owned);
        for label in labels {
            if !is_main_label(label, names) {
                continue;
            }
            if let Some((path, _)) = label_path(label, package, names) {
                inputs.files.push(ModuleInput {
                    path,
                    extension: extension.clone(),
                    tag: tag.clone(),
                    hub: hub.clone(),
                });
            }
        }
    }
}

pub(super) fn value_labels<'a>(value: &'a Value, labels: &mut Vec<&'a str>, complete: &mut bool) {
    match value {
        Value::Str(literal) => labels.push(&literal.value),
        Value::List(items) => {
            for item in items {
                value_labels(item, labels, complete);
            }
        }
        Value::Dict(entries) => {
            for entry in entries {
                let (key, item) = (&entry.0, &entry.1);
                value_labels(key, labels, complete);
                value_labels(item, labels, complete);
            }
        }
        Value::Ident(name) if matches!(name.as_str(), "True" | "False" | "None") => {}
        Value::Ident(_) | Value::Computed { .. } => *complete = false,
    }
}

pub(super) fn binding_arg(call: &Call, index: usize, key: &str) -> Option<String> {
    match call.positional.get(index).or_else(|| call.arg(key)) {
        Some(Value::Str(literal)) => Some(literal.value.clone()),
        _ => None,
    }
}
