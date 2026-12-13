use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use std::fs;
use std::path::Path;

use dx_module_bazel::{ModuleFile, Value, label_path, load_with_includes};
use serde_json::Value as Json;

use super::baseline::ModuleState;
use crate::resolve::{QueryRunner, SeedRepos};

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

#[inline]
#[must_use]
pub fn seed_repos(
    base: &ModuleState,
    head: &ModuleState,
    changed: &BTreeSet<String>,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Option<SeedRepos> {
    if base.mapping != head.mapping {
        return None;
    }
    let mut repos = SeedRepos {
        changed: BTreeSet::new(),
        mapping: head.mapping.clone(),
    };
    if changed.is_empty() {
        return Some(repos);
    }
    let origins = head.repos.origins();
    if origins.is_empty() {
        return None;
    }
    let modules = module_deps(workspace, runner, startup_options)?;
    let overrides = module_overrides(workspace)?;
    let injected: BTreeSet<(String, String)> = overrides
        .extensions
        .iter()
        .filter_map(|(bzl, name)| Some((module_of_label(bzl, &head.mapping)?, name.clone())))
        .collect();
    let all: Vec<&str> = head.repos.map().keys().map(String::as_str).collect();
    repos.changed = content_changed(changed, origins, &all, &modules, &injected);
    Some(repos)
}

fn module_of_label(label: &str, mapping: &BTreeMap<String, String>) -> Option<String> {
    if label.starts_with("//") {
        return Some(String::new());
    }
    let repo = label.strip_prefix("@@").map_or_else(
        || {
            let apparent = label.strip_prefix('@')?.split_once("//")?.0;
            mapping.get(apparent).cloned()
        },
        |rest| rest.split_once("//").map(|(repo, _)| repo.to_owned()),
    )?;
    Some(owner(&repo).0)
}

pub(super) struct Modules {
    pub(super) deps: BTreeMap<String, BTreeSet<String>>,
    pub(super) root: String,
}

fn module_deps(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Option<Modules> {
    let mut argv = dx_process::settingless_argv(dx_process::SettinglessVerb::Mod, startup_options);
    argv.extend(["graph", "--output=json"].map(str::to_owned));
    let result = runner.run_query(&argv, workspace).ok()?;
    if result.code != Some(0i32) {
        return None;
    }
    let graph: Json = serde_json::from_slice(&result.stdout).ok()?;
    let mut modules = Modules {
        deps: BTreeMap::new(),
        root: graph.get("name")?.as_str()?.to_owned(),
    };
    let mut pending = vec![&graph];
    while let Some(node) = pending.pop() {
        let name = node.get("name").and_then(Json::as_str)?;
        for dep in node
            .get("dependencies")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
        {
            let dep_name = dep.get("name").and_then(Json::as_str)?;
            let _inserted = modules
                .deps
                .entry(name.to_owned())
                .or_default()
                .insert(dep_name.to_owned());
            pending.push(dep);
        }
    }
    Some(modules)
}

pub(super) fn owner(repo: &str) -> (String, Option<&str>) {
    let parts: Vec<&str> = repo.split('+').collect();
    match parts.as_slice() {
        ["", extension, _, ..] => (String::new(), Some(extension)),
        [module, version, extension, _, ..] => (format!("{module}+{version}"), Some(extension)),
        _ => (repo.to_owned(), None),
    }
}

pub(super) fn content_changed(
    changed: &BTreeSet<String>,
    origins: &BTreeMap<String, String>,
    all: &[&str],
    modules: &Modules,
    injected: &BTreeSet<(String, String)>,
) -> BTreeSet<String> {
    let mut canonical: BTreeMap<String, Vec<String>> = BTreeMap::new();
    canonical
        .entry(modules.root.clone())
        .or_default()
        .push(String::new());
    for repo in all {
        if let (module, None) = owner(repo)
            && let Some((name, _)) = module.split_once('+')
        {
            canonical.entry(name.to_owned()).or_default().push(module);
        }
    }
    let users: Vec<(String, Vec<String>)> = modules
        .deps
        .iter()
        .flat_map(|(name, deps)| {
            let seen: Vec<String> = deps
                .iter()
                .flat_map(|dep| canonical.get(dep).into_iter().flatten().cloned())
                .collect();
            canonical
                .get(name)
                .into_iter()
                .flatten()
                .map(move |module| (module.clone(), seen.clone()))
        })
        .collect();
    let extension_repos: Vec<(&str, String, &str)> = all
        .iter()
        .filter_map(|repo| match owner(repo) {
            (module, Some(extension)) => Some((*repo, module, extension)),
            (_, None) => None,
        })
        .collect();
    let mut tainted: BTreeSet<String> = changed.clone();
    loop {
        let before = tainted.len();
        let hot: BTreeSet<String> = tainted.iter().map(|repo| owner(repo).0).collect();
        tainted.extend(hot.iter().cloned());
        for (module, seen) in &users {
            if seen.iter().any(|dep| hot.contains(dep)) {
                let _inserted = tainted.insert(module.clone());
            }
        }
        let hot_extensions: BTreeSet<(String, &str)> = extension_repos
            .iter()
            .filter(|(repo, _, _)| tainted.contains(*repo))
            .map(|(_, module, extension)| (module.clone(), *extension))
            .collect();
        let root_tainted = tainted.contains("");
        for (repo, module, extension) in &extension_repos {
            if tainted.contains(module)
                || hot_extensions.contains(&(module.clone(), *extension))
                || (root_tainted && injected.contains(&(module.clone(), (*extension).to_owned())))
            {
                let _inserted = tainted.insert((*repo).to_owned());
            }
        }
        for (repo, origin) in origins {
            if tainted.contains(origin) {
                let _inserted = tainted.insert(repo.clone());
            }
        }
        if tainted.len() == before {
            break;
        }
    }
    let mut content = changed.clone();
    content.extend(
        origins
            .iter()
            .filter(|(_, origin)| tainted.contains(*origin))
            .map(|(repo, _)| repo.clone()),
    );
    content
}
