use super::MODULE_BAZEL;
use super::backends::hex_backend;
use super::hubs::{check_cargo_hub, check_maven_hub, maven_resolver_set};
use super::layouts::{
    check_ansible_layout, check_cabal_layout, check_composer_layout, check_cpan_layout,
    check_go_layout, check_julia_layout, check_opam_layout, check_pinned_lock,
};
use super::lock_files::{cargo_lock, mix_lock};
use super::npm::check_npm_layout;
use super::types::{DependencySetsError, ResolvedSet};
use super::uv::check_uv_settings;
use crate::lock_hubs::root_match;
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::Ecosystem;
use dx_error::{ErrorKind as Fault, line_at};
use dx_path_resolve::workspace;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::path::PathBuf;

#[inline]
pub fn check_files(
    workspace: &Path,
    set: &ResolvedSet,
    need_lock: bool,
) -> Result<(), DependencySetsError> {
    let missing = |path: &str| DependencySetsError::MissingFile {
        name: set.name.clone(),
        path: path.to_owned(),
        rel: MODULE_BAZEL.to_owned(),
    };
    let outside = |path: &str| DependencySetsError::OutsideWorkspace {
        name: set.name.clone(),
        path: path.to_owned(),
        rel: MODULE_BAZEL.to_owned(),
    };
    for path in &set.manifests {
        let (dir, name) = path.rsplit_once('/').unwrap_or((".", path.as_str()));
        let found = root_match(&workspace.join(dir), name)
            .map_err(read_failed(path))?
            .map(|file| in_dir(dir, &file));
        let _output_3 = resolve_existing(
            workspace,
            found.as_deref().unwrap_or(path),
            &missing,
            &outside,
        )?;
    }
    for path in &set.locks {
        if need_lock {
            let _output_2 = resolve_existing(workspace, path, &missing, &outside)?;
        } else {
            match workspace::resolve_target_in_workspace(workspace, path) {
                Ok(resolved) if resolved.is_dir() => return Err(directory(path)),
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) if error.kind() == ErrorKind::InvalidInput => {
                    return Err(outside(path));
                }
                Err(error) => {
                    return Err(DependencySetsError::Read {
                        detail: error.to_string(),
                        rel: path.clone(),
                    });
                }
            }
        }
    }
    Ok(())
}

fn resolve_existing(
    workspace: &Path,
    path: &str,
    missing: &dyn Fn(&str) -> DependencySetsError,
    outside: &dyn Fn(&str) -> DependencySetsError,
) -> Result<PathBuf, DependencySetsError> {
    match workspace::resolve_in_workspace(workspace, path) {
        Ok(resolved) if resolved.is_dir() => Err(directory(path)),
        Ok(resolved) if resolved.is_file() => {
            let _opened = fs::File::open(&resolved).map_err(read_failed(path))?;
            Ok(resolved)
        }
        Ok(_) => Err(missing(path)),
        Err(error) if error.kind() == ErrorKind::NotFound => Err(missing(path)),
        Err(error) if error.kind() == ErrorKind::InvalidInput => Err(outside(path)),
        Err(error) => Err(DependencySetsError::Read {
            detail: error.to_string(),
            rel: path.to_owned(),
        }),
    }
}

fn directory(rel: &str) -> DependencySetsError {
    read_failed(rel)(ErrorKind::IsADirectory.into())
}

pub(super) fn read_or(
    rel: &str,
    other: impl Fn(&io::Error) -> DependencySetsError,
) -> impl Fn(io::Error) -> DependencySetsError {
    move |error| {
        if Fault::of_io(&error) == Fault::Infra {
            read_failed(rel)(error)
        } else {
            other(&error)
        }
    }
}

pub(super) fn read_failed(rel: &str) -> impl Fn(io::Error) -> DependencySetsError {
    move |error| {
        let (detail, rel) = (error.to_string(), rel.to_owned());
        if error.kind() == ErrorKind::InvalidData {
            DependencySetsError::NotUtf8 { detail, rel }
        } else {
            DependencySetsError::Read { detail, rel }
        }
    }
}

pub(super) fn toml_table(rel: &str, text: &str) -> Result<toml::Table, DependencySetsError> {
    toml::from_str(text).map_err(|error| DependencySetsError::InvalidToml {
        detail: error.to_string().trim_end().to_owned(),
        line: error.span().map(|span| line_at(text, span.start)),
        rel: rel.to_owned(),
    })
}

pub(super) fn optional_toml(
    rel: &str,
    read: io::Result<String>,
) -> Result<Option<toml::Table>, DependencySetsError> {
    if_exists(read)
        .map_err(read_failed(rel))?
        .map(|text| toml_table(rel, &text))
        .transpose()
}

pub(super) fn uv_workspace_root(workspace: &Path, rel: &str) -> Result<bool, DependencySetsError> {
    let parsed = optional_toml(rel, fs::read_to_string(workspace.join(rel)))?;
    Ok(parsed
        .and_then(|table| table.get("tool")?.get("uv")?.get("workspace").map(|_| ()))
        .is_some())
}

pub(super) fn parent_dirs(dir: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut current = Some(dir);
    while let Some(here) = current {
        out.push(here);
        current = match here.rsplit_once('/') {
            Some((parent, _)) => Some(parent),
            None if here != "." => Some("."),
            None => None,
        };
    }
    out
}

pub(super) fn in_dir(dir: &str, file: &str) -> String {
    match dir {
        "." => file.to_owned(),
        _ => format!("{dir}/{file}"),
    }
}

#[inline]
pub fn check_backend_settings(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(), DependencySetsError> {
    match set.ecosystem {
        Ecosystem::Uv => check_uv_settings(workspace, set),
        Ecosystem::Npm => check_npm_layout(workspace, set),
        Ecosystem::Cpan => check_cpan_layout(workspace, set),
        Ecosystem::Hex => match hex_backend(set)? {
            Some(_) => Ok(()),
            None => check_pinned_lock(set, mix_lock()?),
        },
        Ecosystem::Julia => check_julia_layout(workspace, set),
        Ecosystem::Composer => check_composer_layout(set),
        Ecosystem::Opam => check_opam_layout(set),
        Ecosystem::Ansible => check_ansible_layout(set),
        Ecosystem::Cabal => check_cabal_layout(workspace, set),
        Ecosystem::Cargo => {
            check_pinned_lock(set, cargo_lock()?)?;
            check_cargo_hub(workspace, set).map(|_| ())
        }
        Ecosystem::Maven if maven_resolver_set(workspace, set) => {
            check_pinned_lock(set, Ecosystem::Maven.lockfile())
        }
        Ecosystem::Maven => check_maven_hub(workspace, set).map(|_| ()),
        Ecosystem::Go => check_go_layout(workspace, set),
        other @ (Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Nuget
        | Ecosystem::Pub
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::SwiftPm
        | Ecosystem::Bicep) => match other.lockfiles().first() {
            Some(lock) if other.lock_required() => check_pinned_lock(set, lock),
            _ => Ok(()),
        },
    }
}
