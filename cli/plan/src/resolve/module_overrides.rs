use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use std::fs;
use std::path::Path;

use dx_module_bazel::{ModuleFile, Value, label_path, load_with_includes};

pub(crate) struct Overrides {
    pub(crate) extensions: BTreeSet<(String, String)>,
    pub(crate) text: String,
}

pub(crate) fn module_overrides(workspace: &Path) -> Option<Overrides> {
    let root = fs::read_to_string(workspace.join("MODULE.bazel")).ok()?;
    let read_include = |label: &str| {
        let rel = label_path(label)?;
        fs::read_to_string(workspace.join(&rel)).map_err(|error| format!("{rel}: {error}"))
    };
    let files = load_with_includes(&root, &read_include).ok()?;
    let mut overrides = Overrides {
        extensions: BTreeSet::new(),
        text: String::new(),
    };
    for file in &files {
        overrides_in(file, &mut overrides)?;
    }
    Some(overrides)
}

fn overrides_in(file: &ModuleFile, overrides: &mut Overrides) -> Option<()> {
    let literal = |value: Option<&Value>| Some(value?.as_str_literal()?.value.clone());
    let proxies: BTreeMap<&str, (String, String)> = file
        .calls_named("use_extension")
        .filter_map(|call| {
            let bzl = literal(
                call.positional
                    .first()
                    .or_else(|| call.arg("extension_bzl_file")),
            )?;
            let name = literal(
                call.positional
                    .get(1)
                    .or_else(|| call.arg("extension_name")),
            )?;
            Some((call.binding.as_deref()?, (bzl, name)))
        })
        .collect();
    for call in file
        .calls()
        .iter()
        .filter(|call| matches!(call.name.as_str(), "override_repo" | "inject_repo"))
    {
        let (bzl, name) = call
            .positional
            .first()
            .and_then(Value::as_ident)
            .and_then(|binding| proxies.get(binding))?;
        let source = file.source().get(call.span.clone())?;
        writeln!(overrides.text, "{bzl} {name} {source}").ok()?;
        let _inserted = overrides.extensions.insert((bzl.clone(), name.clone()));
    }
    Some(())
}
