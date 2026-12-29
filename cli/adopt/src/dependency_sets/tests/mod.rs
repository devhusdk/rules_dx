use crate::dependency_sets::validation::{check_conflicts, hub_set};
use crate::dependency_sets::{
    DependencySetsError, Ecosystem, Registry, ResolvedTarget, discover_with_dirs, select,
    split_selectors,
};
use alloc::collections::BTreeMap;
use dx_testing::cli::strings;
use std::io::ErrorKind;

mod audit_table;
mod cargo_sets;
mod ecosystem_tags;
mod go_sets;
mod hubs;
#[cfg(unix)]
mod link_confinement;
mod maven_sets;
mod members;
mod module_loading;
mod npm_sets;
mod nuget_sets;
mod pinned_locks;
mod python_version;
mod selection;
mod settings;

fn resolve(
    registry: &Registry,
    selectors: &[String],
) -> Result<Vec<ResolvedTarget>, DependencySetsError> {
    let split = split_selectors(registry, selectors)?;
    Ok(select(registry, &split.sets, split.packages))
}

pub(super) const NPM_EXT: &str =
    "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n";

pub(super) const UV_EXT: &str = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\n";

type Spec<'src> = (&'src str, Ecosystem, &'src [&'src str], &'src [&'src str]);

pub(super) fn try_registry(specs: &[Spec<'_>]) -> Result<Registry, DependencySetsError> {
    let mut sets = Vec::new();
    for spec in specs {
        sets.push(hub_set(spec.0, spec.1, strings(spec.2), strings(spec.3))?);
    }
    check_conflicts(&sets)?;
    sets.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(Registry { sets })
}

pub(super) fn registry(specs: &[Spec<'_>]) -> Registry {
    try_registry(specs).expect("valid registry")
}

pub(super) fn two_uv() -> Registry {
    registry(&[
        (
            "frontend",
            Ecosystem::Uv,
            &["apps/frontend/pyproject.toml"],
            &["apps/frontend/uv.lock"],
        ),
        (
            "worker",
            Ecosystem::Uv,
            &["services/worker/pyproject.toml"],
            &["services/worker/uv.lock"],
        ),
    ])
}

pub(super) fn discovered(
    root: &str,
    files: &[(&str, &str)],
) -> Result<Option<Registry>, DependencySetsError> {
    let files_next: BTreeMap<String, String> = files
        .iter()
        .map(|entry| (entry.0.to_owned(), entry.1.to_owned()))
        .collect();
    discover_with_dirs(
        root,
        &|rel: &str| {
            files_next
                .get(rel)
                .cloned()
                .ok_or_else(|| ErrorKind::NotFound.into())
        },
        &|_: &str| Ok(Vec::new()),
        &|dir: &str| {
            Ok(files_next
                .keys()
                .map(|rel| rel.rsplit_once('/').unwrap_or((".", rel.as_str())))
                .filter(|entry| entry.0 == dir)
                .map(|entry| entry.1.to_owned())
                .collect())
        },
    )
}

pub(super) fn found(root: &str, files: &[(&str, &str)]) -> Registry {
    discovered(root, files)
        .expect("valid hubs")
        .expect("hubs present")
}
