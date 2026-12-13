use crate::load_graph::impact::{BzlImpact, bzl_impact, compared_bzl_impact, repo_impact};
use std::path::Path;

pub(super) fn aspect(
    reason: &str,
    aspects: &[&str],
    names: &[&str],
    packages: &[&str],
) -> BzlImpact {
    BzlImpact::Aspect {
        reason: reason.to_owned(),
        aspects: aspects.iter().map(ToString::to_string).collect(),
        names: names.iter().map(ToString::to_string).collect(),
        packages: packages.iter().map(ToString::to_string).collect(),
    }
}

pub(super) fn extension(path: &str, names: &[&str], packages: &[&str]) -> (String, BzlImpact) {
    (
        path.to_owned(),
        BzlImpact::Extensions {
            names: names.iter().map(ToString::to_string).collect(),
            packages: packages.iter().map(ToString::to_string).collect(),
        },
    )
}

pub(super) fn global(path: &str, reason: &str) -> (String, BzlImpact) {
    (
        path.to_owned(),
        BzlImpact::Global(format!("{reason} {path}")),
    )
}

pub(super) fn impact(root: &Path, changed: &[&str], aspects: &[&str]) -> Vec<(String, BzlImpact)> {
    let changed: Vec<String> = changed.iter().map(ToString::to_string).collect();
    let aspects: Vec<String> = aspects.iter().map(ToString::to_string).collect();
    bzl_impact(root, &changed, &aspects)
        .expect("load graph")
        .into_iter()
        .collect()
}

pub(super) fn compared(root: &Path, changed: &[&str]) -> Vec<(String, BzlImpact)> {
    let changed: Vec<String> = changed.iter().map(ToString::to_string).collect();
    compared_bzl_impact(root, &changed, &[])
        .expect("load graph")
        .into_iter()
        .collect()
}

pub(super) fn packages(path: &str, packages: &[&str]) -> (String, BzlImpact) {
    (
        path.to_owned(),
        BzlImpact::Packages(packages.iter().map(ToString::to_string).collect()),
    )
}

pub(super) fn repo_effects(
    root: &Path,
    repos: &[&str],
    aspects: &[&str],
) -> Vec<(String, BzlImpact)> {
    let repos: Vec<String> = repos.iter().map(ToString::to_string).collect();
    let aspects: Vec<String> = aspects.iter().map(ToString::to_string).collect();
    repo_impact(root, &repos, &aspects)
        .expect("load graph")
        .into_iter()
        .collect()
}

pub(super) fn repo_global(repo: &str, reason: &str) -> (String, BzlImpact) {
    (
        repo.to_owned(),
        BzlImpact::Global(format!("{reason} @{repo}")),
    )
}
