pub mod build_edit;
pub mod flow;
pub mod identity;

extern crate alloc;

mod edits;
mod globals;
mod includes;
mod locks;
mod maven;
mod parse;
mod queries;
mod text;
mod types;
mod version;

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub use globals::globals;
pub use includes::{
    LoadError, include_rel, label_path, load_with_includes, load_with_includes_labeled,
};
use parse::parse_starlark;
pub use parse::{load_labels, loaded_calls, string_literals};
pub use types::{
    AnsibleCollections, Arg, BicepLock, Call, CargoHub, ComposerLock, CpanInstall, DubLock,
    FpmLock, GoModFile, HaskellPackages, JuliaManifest, LuaRocksLock, MavenInstall, MixLock,
    ModuleError, NewTag, NpmLock, NugetLock, OpamPackages, PubLock, RepinPolicy, RubyLock, Str,
    SwiftPmLock, UvProject, Value, ZigLock,
};
pub use version::compare_module_versions;

pub const FLOOR_MARKER: &str = "# floor: ";

const MAVEN_MODULE: &str = "rules_jvm_external";

const RS_MODULE: &str = "rules_rs";

const JS_MODULE: &str = "aspect_rules_js";

const PY_MODULE: &str = "rules_py";

const DX_UV_EXTENSIONS: [&str; 3] = ["uv", "quality_uv", "grpc_uv"];

const GAZELLE_MODULE: &str = "gazelle";

const RUBY_MODULE: &str = "rules_dx";

const DART_MODULE: &str = "rules_dart";

const FLUTTER_MODULE: &str = "rules_flutter";

const JULIA_MODULE: &str = "rules_julia";

const RULES_DX: &str = "rules_dx";

type Dicts = HashMap<String, Vec<(String, String)>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleFile {
    calls: Vec<Call>,
    source: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Globals {
    pub loads: BTreeMap<String, (String, String)>,
    pub reads: BTreeMap<String, BTreeSet<String>>,
}

impl Globals {
    #[inline]
    #[must_use]
    pub fn needs(&self, name: &str) -> BTreeSet<(&str, &str)> {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut pending = vec![name];
        while let Some(current) = pending.pop() {
            if !seen.insert(current) {
                continue;
            }
            if let Some(reads) = self.reads.get(current) {
                pending.extend(reads.iter().map(String::as_str));
            }
        }
        seen.into_iter()
            .filter_map(|entry| self.loads.get(entry))
            .map(|pair| (pair.0.as_str(), pair.1.as_str()))
            .collect()
    }

    fn reached(&self, names: &BTreeSet<String>) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut pending: Vec<&String> = names.iter().collect();
        while let Some(name) = pending.pop() {
            let Some(reads) = self.reads.get(name) else {
                continue;
            };
            if seen.insert(name.clone()) {
                pending.extend(reads);
            }
        }
        seen
    }
}

#[must_use]
#[inline]
pub fn rules_dx_repo(workspace: &Path) -> String {
    let read_include = |label: &str| {
        label_path(label)
            .and_then(|rel| {
                fs::read_to_string(workspace.join(&rel)).map_err(|error| format!("{rel}: {error}"))
            })
            .map_err(|error| format!("workspace input {label}: {error}"))
    };
    fs::read_to_string(workspace.join("MODULE.bazel")).map_or_else(
        |_| RULES_DX.to_owned(),
        |text| rules_dx_repo_with(&text, &read_include),
    )
}

#[must_use]
#[inline]
pub fn rules_dx_repo_of(module_text: &str) -> String {
    rules_dx_repo_with(module_text, &|_| Err("no includes".to_owned()))
}

fn rules_dx_repo_with(
    module_text: &str,
    read_include: &dyn Fn(&str) -> Result<String, String>,
) -> String {
    let repo = match load_with_includes(module_text, read_include) {
        Ok(files) => files.iter().find_map(repo_in_file).map(str::to_owned),
        Err(_) => ModuleFile::parse(module_text)
            .ok()
            .and_then(|file| repo_in_file(&file).map(str::to_owned)),
    };
    match repo {
        Some(repo) if valid_repo_name(&repo) => repo,
        _ => RULES_DX.to_owned(),
    }
}

fn repo_in_file(file: &ModuleFile) -> Option<&str> {
    match file
        .calls_named("module")
        .find(|call| call.str("name") == Some(RULES_DX))
    {
        Some(call) => Some(call.str("repo_name").unwrap_or(RULES_DX)),
        None => file.repo_name(RULES_DX),
    }
}

fn valid_repo_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}
