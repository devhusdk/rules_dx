use alloc::collections::BTreeSet;
use dx_error::DxError;
use dx_path::label::{Label, repo_of};
use std::path::Path;

use super::bazelrc::BazelrcRoots;
use super::graph::LoadGraph;
use super::labels::{label_path, main_repo, repo_matches};
use super::module_roots::ModuleRoots;
use super::source::read;
use super::tokens::string_literals;

pub(super) fn toolchain_build_roots(
    graph: &mut LoadGraph<'_>,
    roots: &ModuleRoots,
    bazelrc: &BazelrcRoots,
    builds: &[(String, String)],
    platforms_only: bool,
) -> Result<Vec<String>, DxError> {
    let patterns = roots
        .toolchains
        .iter()
        .filter(|entry| !platforms_only || roots.platforms.contains(*entry))
        .map(|entry| {
            let (pattern, package) = (&entry.0, &entry.1);
            (pattern.as_str(), package.as_str())
        })
        .chain(
            bazelrc
                .toolchains
                .iter()
                .filter(|pattern| !platforms_only || bazelrc.platforms.contains(*pattern))
                .map(|pattern| (pattern.as_str(), "")),
        );
    let mut found = Vec::new();
    for (pattern, package) in patterns {
        found.extend(pattern_builds(pattern, package, &roots.names, builds));
    }
    let implementation = implementation_roots(graph, &found, &roots.deps)?;
    found.extend(implementation);
    Ok(found)
}

pub(super) fn implementation_roots(
    graph: &mut LoadGraph<'_>,
    toolchain_builds: &[String],
    deps: &BTreeSet<String>,
) -> Result<Vec<String>, DxError> {
    let mut roots = Vec::new();
    let mut repos: BTreeSet<String> = BTreeSet::new();
    for rel in toolchain_builds {
        let Some(source) = read(graph.workspace, rel)? else {
            continue;
        };
        let package = rel.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
        for label in toolchain_attr_labels(&source) {
            if let Some((target, _)) = label_path(label, &package, &graph.names) {
                let dir = target.rsplit_once('/').map_or("", |(dir, _)| dir);
                for name in ["BUILD.bazel", "BUILD"] {
                    let build = if dir.is_empty() {
                        name.to_owned()
                    } else {
                        format!("{dir}/{name}")
                    };
                    if graph.workspace.join(&build).is_file() {
                        graph.add(&build, dir)?;
                        roots.push(build);
                    }
                }
            } else if let Some(repo) = repo_of(label).filter(|repo| !deps.contains(*repo)) {
                let _inserted = repos.insert(repo.to_owned());
            }
        }
    }
    if repos.is_empty() {
        return Ok(roots);
    }
    let candidates: Vec<String> = graph
        .loads
        .keys()
        .filter(|rel| {
            Path::new(rel)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bzl"))
        })
        .cloned()
        .collect();
    for rel in candidates {
        let Some(source) = read(graph.workspace, &rel)? else {
            continue;
        };
        let literals = string_literals(&source);
        if !literals
            .iter()
            .any(|lit| repos.iter().any(|repo| repo_matches(lit, repo)))
        {
            continue;
        }
        let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
        roots.push(rel.clone());
        for lit in literals {
            if !Path::new(lit)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bzl"))
            {
                continue;
            }
            if let Some((target, package)) = label_path(lit, &dir, &graph.names) {
                graph.add(&target, &package)?;
                roots.push(target);
            }
        }
    }
    Ok(roots)
}

pub(super) fn pattern_builds(
    pattern: &str,
    package: &str,
    names: &[String],
    builds: &[(String, String)],
) -> Vec<String> {
    if pattern.starts_with('-') {
        return Vec::new();
    }
    let spec = match Label::parse(pattern) {
        Some(label) if label.relative => package,
        Some(label) => {
            if label
                .repo_name()
                .is_some_and(|repo| !main_repo(repo, names))
            {
                return Vec::new();
            }
            label.package
        }
        None if pattern.starts_with(['@', ':']) || pattern.starts_with("//") => {
            return Vec::new();
        }
        None => {
            let joined = if package.is_empty() {
                pattern.to_owned()
            } else {
                format!("{package}/{pattern}")
            };
            let mut found = pattern_builds(&format!("//{joined}"), "", names, builds);
            if !pattern.contains('/') && !pattern.contains(':') {
                found.extend(pattern_builds(&format!("//{package}"), "", names, builds));
            }
            return found;
        }
    };
    if spec.split('/').any(|part| part == "..") {
        return Vec::new();
    }
    let recursive = if spec == "..." {
        Some("")
    } else {
        spec.strip_suffix("/...")
    };
    builds
        .iter()
        .filter(|entry| {
            let build_package = entry.1.as_str();
            match recursive {
                Some("") => true,
                Some(prefix) => {
                    build_package == prefix
                        || build_package
                            .strip_prefix(prefix)
                            .is_some_and(|tail| tail.starts_with('/'))
                }
                None => build_package == spec,
            }
        })
        .map(|entry| entry.0.clone())
        .collect()
}

pub(super) fn toolchain_attr_labels(source: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (at, _) in source.match_indices("toolchain") {
        let Some((head, from_at)) = source.split_at_checked(at) else {
            continue;
        };
        let before = head.chars().next_back();
        if before.is_some_and(|ch| ch.is_alphanumeric() || ch == '_') {
            continue;
        }
        let Some(tail) = from_at.strip_prefix("toolchain") else {
            continue;
        };
        let tail = tail.trim_start();
        let Some(tail) = tail.strip_prefix('=') else {
            continue;
        };
        let Some(tail) = tail.trim_start().strip_prefix('"') else {
            continue;
        };
        if let Some((label, _)) = tail.split_once('"') {
            found.push(label);
        }
    }
    found
}
