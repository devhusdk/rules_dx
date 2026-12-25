pub mod flow;
pub mod identity;

extern crate alloc;

mod edits;
mod ignored;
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

use core::convert::Infallible;
use dx_atomic_fs::path_io::{PathIoError, if_exists};
use dx_error::{DxError, Location};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub use ignored::{IgnoredDirs, REPO_BAZEL, with_ignored_dirs};
pub use includes::{
    LoadError, include_rel, label_path, load_with_includes, load_with_includes_labeled,
};
use parse::parse_starlark;
pub use parse::{load_labels, loaded_calls};
pub use text::{local_rules_dx, starlark_string};
pub use types::{
    AnsibleCollections, Arg, BicepLock, Call, CargoHub, ComposerLock, CpanInstall, DubLock,
    FpmLock, GoModFile, HaskellPackages, JuliaManifest, LuaRocksLock, MavenInstall, MixLock,
    ModuleError, NewTag, NpmLock, NugetLock, OpamPackages, PowerShellLock, PubLock, RepinPolicy,
    RubyLock, Str, SwiftPmLock, UvProject, Value, ZigLock,
};
pub use version::compare_module_versions;

pub const FLOOR_MARKER: &str = "# floor: ";

pub const MODULE_BAZEL: &str = "MODULE.bazel";

const MAVEN_MODULE: &str = "rules_jvm_external";

const DX_MAVEN_EXTENSION: &str = "quality_maven";

const RS_MODULE: &str = "rules_rs";

const JS_MODULE: &str = "aspect_rules_js";

const PY_MODULE: &str = "rules_py";

const DX_UV_EXTENSIONS: [&str; 3] = ["uv", "quality_uv", "grpc_uv"];

const GAZELLE_MODULE: &str = "gazelle";

const RUBY_MODULE: &str = "rules_dx";

const DART_MODULE: &str = "rules_dart";

const FLUTTER_MODULE: &str = "rules_flutter";

const JULIA_MODULE: &str = "rules_julia";

pub const RULES_DX: &str = "rules_dx";

type Dicts = HashMap<String, Vec<(String, String)>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleFile {
    calls: Vec<Call>,
    source: String,
}

#[inline]
pub fn rules_dx_repo(workspace: &Path) -> Result<String, PathIoError> {
    let read_include = |label: &str| {
        label_path(label).map_or_else(
            |_| Ok(String::new()),
            |rel| read_module(&workspace.join(rel)),
        )
    };
    rules_dx_repo_with(&read_module(&workspace.join(MODULE_BAZEL))?, &read_include)
}

#[must_use]
#[inline]
pub fn respell_rules_dx(repo: &str, text: &str) -> String {
    text.replace("@rules_dx//", &format!("@{repo}//"))
}

#[inline]
pub fn workspace_label(workspace: &Path, label: &str) -> Result<String, DxError> {
    match rules_dx_repo(workspace) {
        Ok(repo) => Ok(respell_rules_dx(&repo, label)),
        Err(error) => Err(DxError::from_io(error.to_string(), error.io_error())
            .with_location(Some(Location::within(workspace, error.path())))),
    }
}

#[must_use]
#[inline]
pub fn rules_dx_repo_of(module_text: &str) -> String {
    let Ok(repo) = rules_dx_repo_with::<Infallible>(module_text, &|_| Ok(String::new()));
    repo
}

#[inline]
pub fn read_module(path: &Path) -> Result<String, PathIoError> {
    let bytes = if_exists(fs::read(path))
        .map_err(|source| PathIoError::Read {
            path: path.to_path_buf(),
            source,
        })?
        .unwrap_or_default();
    Ok(String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{feff}')
        .to_owned())
}

fn rules_dx_repo_with<E>(
    module_text: &str,
    read_include: &dyn Fn(&str) -> Result<String, E>,
) -> Result<String, E> {
    let root = ModuleFile::parse(module_text).ok();
    if root
        .as_ref()
        .is_some_and(|file| repo_in_file(file).is_some())
    {
        return Ok(rules_dx_repo_in(root.as_ref()));
    }
    match load_with_includes(module_text, read_include) {
        Ok(files) => Ok(rules_dx_repo_in(&files)),
        Err(LoadError::Parse(_)) => Ok(RULES_DX.to_owned()),
        Err(LoadError::Read(error)) => Err(error),
    }
}

#[inline]
pub fn rules_dx_repo_in<'file>(files: impl IntoIterator<Item = &'file ModuleFile>) -> String {
    files
        .into_iter()
        .find_map(repo_in_file)
        .filter(|name| valid_repo_name(name))
        .unwrap_or(RULES_DX)
        .to_owned()
}

#[must_use]
#[inline]
pub fn rules_dx_labels(files: &[(Option<String>, ModuleFile)], label: &str) -> Vec<String> {
    let repo = files
        .iter()
        .find_map(|entry| repo_in_file(&entry.1))
        .unwrap_or(RULES_DX);
    let mut labels = vec![format!("@{repo}{label}")];
    if files.iter().any(|entry| {
        entry
            .1
            .calls_named("module")
            .any(|call| call.str("name") == Some(RULES_DX))
    }) {
        labels.push(label.to_owned());
    }
    labels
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
