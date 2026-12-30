pub mod flow;
pub mod identity;

extern crate alloc;

mod build_edits;
mod edits;
mod ignored;
mod imports;
mod includes;
mod locks;
mod maven;
mod parse;
mod queries;
mod release;
mod repo_names;
mod text;
mod types;
mod version;

#[cfg(test)]
mod tests;

use dx_atomic_fs::path_io::{PathIoError, if_exists};
use dx_error::{DxError, Location};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub use build_edits::NewAttribute;
pub use ignored::{IgnoredDirs, REPO_BAZEL, with_ignored_dirs};
pub use imports::{ExtensionImports, RepoImport};
use includes::module_place;
pub use includes::{
    LoadError, include_rel, label_path, load_with_includes, load_with_includes_labeled,
};
use parse::parse_starlark;
pub use parse::{BuildLabels, build_labels, load_labels, loaded_calls};
pub use release::{
    DEFAULT_RELEASE_BASE, ReleaseSource, is_loopback_http, is_release_override, release_base,
    release_url, source_archive_name,
};
use repo_names::RepoNames;
pub use repo_names::rules_dx_repo_in;
pub use text::{local_rules_dx, starlark_string};
pub use types::{
    AnsibleCollections, AptLock, Arg, BicepLock, Call, CargoHub, ComposerLock, CpanInstall,
    DubLock, ExtensionUse, FpmLock, GoModFile, GoRepoName, GoWorkFile, HaskellPackages,
    JuliaManifest, LuaRocksLock, MavenInstall, MixLock, ModuleError, NewTag, NpmLock, NugetLock,
    OpamPackages, PowerShellLock, PubLock, RepinPolicy, RubyLock, Str, SwiftPmLock, TerraformLock,
    UvProject, Value, ZigLock,
};
pub use version::compare_module_versions;

pub const USER_PATCHES_LABEL: &str = "//third_party/rules_dx:rules_dx.MODULE.bazel";

pub const FLOOR_MARKER: &str = "# floor: ";

pub const MODULE_BAZEL: &str = "MODULE.bazel";

const MAVEN_MODULE: &str = "rules_jvm_external";

const DX_MAVEN_EXTENSION: &str = "quality_maven";

const RS_MODULE: &str = "rules_rs";

const JS_MODULE: &str = "aspect_rules_js";

const PY_MODULE: &str = "rules_py";

const DX_UV_EXTENSIONS: [(&str, &str); 3] = [
    ("python", "uv"),
    ("python/private", "quality_uv"),
    ("python/private", "grpc_uv"),
];

const DX_PUB_TOOLS_PACKAGE: &str = "dart/private/tools";
const DX_PUB_TOOLS_EXTENSION: &str = "tool_pub";

const GAZELLE_MODULE: &str = "gazelle";

const APT_MODULE: &str = "bazel_linux_packages";

const RUBY_MODULE: &str = "rules_dx";

const DART_MODULE: &str = "rules_dart";

const FLUTTER_MODULE: &str = "rules_flutter";

const JULIA_MODULE: &str = "rules_julia";

struct UpstreamHub {
    extension: &'static str,
    file: &'static str,
    language: &'static str,
    module: &'static str,
    name: &'static str,
}

const UPSTREAM_HUBS: [UpstreamHub; 5] = [
    UpstreamHub {
        extension: "crate",
        file: "rs:extensions.bzl",
        language: "rust",
        module: RS_MODULE,
        name: "cargo",
    },
    UpstreamHub {
        extension: "uv",
        file: "uv:extensions.bzl",
        language: "python",
        module: PY_MODULE,
        name: "uv",
    },
    UpstreamHub {
        extension: "npm",
        file: "npm:extensions.bzl",
        language: "javascript",
        module: JS_MODULE,
        name: "npm",
    },
    UpstreamHub {
        extension: "pnpm",
        file: "npm:extensions.bzl",
        language: "javascript",
        module: JS_MODULE,
        name: "pnpm",
    },
    UpstreamHub {
        extension: "pub",
        file: "dart/pub:extensions.bzl",
        language: "dart",
        module: DART_MODULE,
        name: "pub",
    },
];

const OTHER_LOCK_EXTENSIONS: [(&str, &str); 5] = [
    (APT_MODULE, "apt"),
    (FLUTTER_MODULE, "pub"),
    (GAZELLE_MODULE, "go_deps"),
    (JULIA_MODULE, "pkg"),
    (MAVEN_MODULE, "maven"),
];

pub const RULES_DX: &str = "rules_dx";

type Dicts = HashMap<String, Vec<(String, String)>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleFile {
    calls: Vec<Call>,
    repos: RepoNames,
    source: String,
}

fn read_in(workspace: &Path, path: &Path) -> Result<String, DxError> {
    read_module(path).map_err(|error| {
        DxError::from_io(error.to_string(), error.io_error())
            .with_location(Some(Location::within(workspace, error.path())))
    })
}

fn read_include_in(workspace: &Path, label: &str) -> Result<String, DxError> {
    let rel = label_path(label).map_err(DxError::failure)?;
    read_in(workspace, &workspace.join(rel))
}

#[inline]
pub fn rules_dx_repo(workspace: &Path) -> Result<String, DxError> {
    rules_dx_repo_with(
        &read_in(workspace, &workspace.join(MODULE_BAZEL))?,
        &|label| read_include_in(workspace, label),
    )
}

#[inline]
pub fn module_uses_rules_dx(workspace: &Path) -> Result<bool, DxError> {
    let module = read_in(workspace, &workspace.join(MODULE_BAZEL))?;
    if ModuleFile::parse(&module).is_ok_and(|root| root.repo_name(RULES_DX).is_some()) {
        return Ok(true);
    }
    Ok(workspace_module_files(workspace)?
        .iter()
        .any(|file| file.repo_name(RULES_DX).is_some()))
}

#[inline]
pub fn workspace_module_files(workspace: &Path) -> Result<Vec<ModuleFile>, DxError> {
    load_with_includes(
        &read_in(workspace, &workspace.join(MODULE_BAZEL))?,
        &|label| read_include_in(workspace, label),
    )
    .map_err(|error| error.into_error(|problem| problem))
}

#[must_use]
#[inline]
pub fn is_lock_extension(module: &str, extension: &str) -> bool {
    UPSTREAM_HUBS
        .iter()
        .map(|hub| (hub.module, hub.extension))
        .chain(OTHER_LOCK_EXTENSIONS)
        .chain(
            DX_UV_EXTENSIONS
                .into_iter()
                .map(|(_, name)| name)
                .chain([DX_MAVEN_EXTENSION, DX_PUB_TOOLS_EXTENSION, "maven"])
                .map(|name| (RULES_DX, name)),
        )
        .any(|known| known == (module, extension))
}

#[must_use]
#[inline]
pub fn respell_rules_dx(repo: &str, text: &str) -> String {
    text.replace("@rules_dx//", &format!("@{repo}//"))
}

#[inline]
pub fn workspace_label(workspace: &Path, label: &str) -> Result<String, DxError> {
    Ok(respell_rules_dx(&rules_dx_repo(workspace)?, label))
}

#[inline]
pub fn rules_dx_repo_of(module_text: &str) -> Result<String, DxError> {
    rules_dx_repo_with(module_text, &|_| Ok(String::new()))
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

fn rules_dx_repo_with(
    module_text: &str,
    read_include: &dyn Fn(&str) -> Result<String, DxError>,
) -> Result<String, DxError> {
    if let Ok(root) = ModuleFile::parse(module_text)
        && let Some(repo) = root.repo_name(RULES_DX)
    {
        return Ok(repo.to_owned());
    }
    let files = load_with_includes_labeled(module_text, read_include)
        .map_err(|error| error.into_error(|problem| problem))?;
    rules_dx_repo_of_files(&files).map(str::to_owned)
}

#[inline]
pub fn rules_dx_repo_of_files(files: &[(Option<String>, ModuleFile)]) -> Result<&str, DxError> {
    rules_dx_repo_in(files.iter().map(|entry| &entry.1)).map_err(|error| {
        let holder = files
            .iter()
            .find(|entry| rules_dx_repo_in([&entry.1]).is_err())
            .and_then(|entry| entry.0.as_deref());
        DxError::failure(error.to_string())
            .with_location(Some(module_place(holder).with_line(error.line())))
    })
}

#[inline]
pub fn rules_dx_labels(
    files: &[(Option<String>, ModuleFile)],
    label: &str,
) -> Result<Vec<String>, DxError> {
    let repo = rules_dx_repo_of_files(files)?;
    let mut labels = vec![format!("@{repo}{label}")];
    if files.iter().any(|entry| {
        entry
            .1
            .calls_named("module")
            .any(|call| call.str("name") == Some(RULES_DX))
    }) {
        labels.push(label.to_owned());
    }
    Ok(labels)
}
