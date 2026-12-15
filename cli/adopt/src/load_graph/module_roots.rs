use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::DxError;
use dx_module_bazel::{Call, ModuleFile, Value};
use std::path::Path;

use super::labels::{label_path, repo_literals};
use super::module_inputs::{ModuleInput, ModuleInputs, binding_arg, scan_inputs};
use super::source::read;

#[derive(Default)]
pub(super) struct Imports {
    pub(super) aliased: BTreeSet<String>,
    pub(super) by_binding: BTreeMap<String, BTreeSet<String>>,
    pub(super) complete: bool,
    pub(super) passes_computed: bool,
    pub(super) unknown: BTreeSet<String>,
}

pub(super) struct ModuleRoots {
    pub(super) deps: BTreeSet<String>,
    pub(super) extensions: Vec<ExtensionRoot>,
    pub(super) inputs: ModuleInputs,
    pub(super) names: Vec<String>,
    pub(super) passes_computed: bool,
    pub(super) platforms: BTreeSet<(String, String)>,
    pub(super) referenced: BTreeSet<String>,
    pub(super) toolchains: Vec<(String, String)>,
}

pub(super) struct ExtensionRoot {
    pub(super) aliased: bool,
    pub(super) imports: BTreeSet<String>,
    pub(super) name: Option<String>,
    pub(super) package: String,
    pub(super) rel: String,
    pub(super) symbol: Option<String>,
    pub(super) tags: Vec<Call>,
}

pub(super) fn module_roots(workspace: &Path) -> Result<ModuleRoots, DxError> {
    let mut roots = ModuleRoots {
        deps: BTreeSet::new(),
        extensions: Vec::new(),
        inputs: ModuleInputs {
            complete: true,
            files: Vec::new(),
        },
        names: Vec::new(),
        passes_computed: false,
        platforms: BTreeSet::new(),
        referenced: BTreeSet::new(),
        toolchains: Vec::new(),
    };
    let mut modules: Vec<(String, String)> = vec![("MODULE.bazel".to_owned(), String::new())];
    let mut seen_modules: BTreeSet<String> = BTreeSet::new();
    while let Some((rel, package)) = modules.pop() {
        if !seen_modules.insert(rel.clone()) {
            continue;
        }
        let Some(source) = read(workspace, &rel)? else {
            if rel == "MODULE.bazel" {
                roots.inputs.complete = false;
                return Ok(roots);
            }
            return Err(DxError::failure(format!("{rel} is included but missing")));
        };
        let file = ModuleFile::parse(&source)
            .map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
        if rel == "MODULE.bazel" {
            roots.names = own_names(&file);
        }
        scan_inputs(&file, &package, &roots.names, &mut roots.inputs);
        roots.deps.extend(dep_repos(&file));
        roots.referenced.extend(
            repo_literals(&source, &roots.names)
                .map_err(|error| DxError::failure(format!("{rel}: {error}")))?,
        );
        let imports = imports_of(&file, &mut roots.referenced);
        roots.passes_computed |= imports.passes_computed;
        for call in file.calls() {
            module_call(
                &mut roots,
                &mut modules,
                &file,
                &imports,
                &rel,
                &package,
                call,
            )?;
        }
    }
    Ok(roots)
}

pub(super) fn main_repo_names(workspace: &Path) -> Result<Vec<String>, DxError> {
    let Some(source) = read(workspace, "MODULE.bazel")? else {
        return Ok(Vec::new());
    };
    let file = ModuleFile::parse(&source)
        .map_err(|error| DxError::failure(format!("MODULE.bazel: {error}")))?;
    Ok(own_names(&file))
}

pub(super) fn module_call(
    roots: &mut ModuleRoots,
    modules: &mut Vec<(String, String)>,
    file: &ModuleFile,
    imports: &Imports,
    rel: &str,
    package: &str,
    call: &Call,
) -> Result<(), DxError> {
    if matches!(
        call.name.as_str(),
        "register_toolchains" | "register_execution_platforms"
    ) {
        if call.unpacked {
            return Err(no_pattern(rel, call));
        }
        for value in &call.positional {
            let Value::Str(pattern) = value else {
                return Err(no_pattern(rel, call));
            };
            let entry = (pattern.value.clone(), package.to_owned());
            if call.name == "register_execution_platforms" {
                let _inserted = roots.platforms.insert(entry.clone());
            }
            roots.toolchains.push(entry);
        }
        return Ok(());
    }
    let (key, name_key) = match call.name.as_str() {
        "use_extension" => ("extension_bzl_file", "extension_name"),
        "use_repo_rule" => ("repo_rule_bzl_file", "repo_rule_name"),
        "include" => ("label", ""),
        _ => return Ok(()),
    };
    let label =
        literal_arg(call, key).map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
    let Some(target) = label_path(label, package, &roots.names) else {
        if call.name == "include" {
            return Err(DxError::failure(format!(
                "{rel}: include {label:?} is not in the main repository"
            )));
        }
        return Ok(());
    };
    if call.name == "include" {
        roots.inputs.files.push(ModuleInput {
            extension: None,
            hub: None,
            path: target.0.clone(),
            tag: "include".to_owned(),
        });
        modules.push(target);
        return Ok(());
    }
    let binding = call.binding.as_deref().unwrap_or_default();
    let known =
        imports.complete && !imports.unknown.contains(binding) && call.arg("isolate").is_none();
    let symbol = binding_arg(call, 1, name_key);
    let prefix = format!("{binding}.");
    roots.extensions.push(ExtensionRoot {
        aliased: imports.aliased.contains(binding),
        imports: imports.by_binding.get(binding).cloned().unwrap_or_default(),
        name: symbol.clone().filter(|_| known),
        package: target.1,
        rel: target.0,
        symbol,
        tags: file
            .calls()
            .iter()
            .filter(|other| other.name.starts_with(&prefix))
            .cloned()
            .collect(),
    });
    Ok(())
}

pub(super) fn imports_of(file: &ModuleFile, referenced: &mut BTreeSet<String>) -> Imports {
    let rules: BTreeSet<&str> = file
        .calls_named("use_repo_rule")
        .filter_map(|call| call.binding.as_deref())
        .collect();
    let mut imports = Imports {
        complete: true,
        ..Imports::default()
    };
    for call in file.calls() {
        if matches!(call.name.as_str(), "inject_repo" | "override_repo") {
            match passed_repos(call) {
                Some(repos) => referenced.extend(repos),
                None => imports.passes_computed = true,
            }
        }
        let (binding, found) = if call.name == "use_repo" {
            let Some(Value::Ident(binding)) = call.positional.first() else {
                imports.complete = false;
                continue;
            };
            if !call.named.is_empty() {
                let _inserted = imports.aliased.insert(binding.clone());
            }
            (binding.as_str(), literal_names(call))
        } else if rules.contains(call.name.as_str()) {
            (
                call.name.as_str(),
                call.str("name").map(|name| vec![name.to_owned()]),
            )
        } else {
            continue;
        };
        match found {
            Some(found) => imports
                .by_binding
                .entry(binding.to_owned())
                .or_default()
                .extend(found),
            None => {
                let _inserted = imports.unknown.insert(binding.to_owned());
            }
        }
    }
    imports
}

pub(super) fn own_names(file: &ModuleFile) -> Vec<String> {
    file.calls_named("module")
        .flat_map(|call| [call.str("name"), call.str("repo_name")])
        .flatten()
        .map(str::to_owned)
        .collect()
}

pub(super) fn dep_repos(file: &ModuleFile) -> impl Iterator<Item = String> + '_ {
    file.calls_named("bazel_dep")
        .filter_map(Call::dep_repo_name)
        .map(str::to_owned)
}

pub(super) fn passed_repos(call: &Call) -> Option<Vec<String>> {
    if call.unpacked {
        return None;
    }
    call.positional
        .iter()
        .skip(1)
        .chain(call.named.iter().map(|entry| &entry.1))
        .map(|value| {
            if let Value::Str(literal) = value {
                Some(literal.value.clone())
            } else {
                None
            }
        })
        .collect()
}

pub(super) fn literal_names(call: &Call) -> Option<Vec<String>> {
    if call.unpacked {
        return None;
    }
    let mut names: Vec<String> = call.named.iter().map(|entry| entry.0.clone()).collect();
    for value in call.positional.iter().skip(1) {
        let Value::Str(literal) = value else {
            return None;
        };
        names.push(literal.value.clone());
    }
    Some(names)
}

pub(super) fn literal_arg<'a>(call: &'a Call, key: &str) -> Result<&'a str, DxError> {
    match call.positional.first().or_else(|| call.arg(key)) {
        Some(Value::Str(literal)) => Ok(&literal.value),
        _ => Err(DxError::failure(format!(
            "{} at line {} has no literal file label",
            call.name, call.line
        ))),
    }
}

pub(super) fn no_pattern(rel: &str, call: &Call) -> DxError {
    DxError::failure(format!(
        "{rel}: {} at line {} has no literal target pattern",
        call.name, call.line
    ))
}
