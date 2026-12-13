use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::DxError;
use dx_path::label::repo_of;
use std::path::Path;

use super::extensions::{ExtensionClosure, extension_repo};
use super::graph::LoadGraph;
use super::impact_graph::impact_graph;
use super::labels::repo_matches;
use super::prefixes::computed_matches;

/// Bzl impact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BzlImpact {
    /// Aspect.
    Aspect {
        /// Reason.
        reason: String,
        /// Labels of the aspects the change reaches.
        aspects: BTreeSet<String>,
        /// Names.
        names: BTreeSet<String>,
        /// Packages.
        packages: BTreeSet<String>,
    },
    /// Extensions.
    Extensions {
        /// Names.
        names: BTreeSet<String>,
        /// Packages.
        packages: BTreeSet<String>,
    },
    /// Global.
    Global(String),
    /// Packages.
    Packages(BTreeSet<String>),
}

pub(super) struct AspectClosure {
    pub(super) computed: BTreeSet<String>,
    pub(super) inputs: BTreeSet<String>,
    pub(super) labels: BTreeSet<String>,
    pub(super) repos: BTreeSet<String>,
}

pub(super) struct ImpactGraph<'a> {
    pub(super) aspect_closures: Vec<AspectClosure>,
    pub(super) aspect_inputs: BTreeSet<String>,
    pub(super) aspect_repos: BTreeSet<String>,
    pub(super) aspects: Vec<String>,
    pub(super) bazelrc_aspect_inputs: BTreeSet<String>,
    pub(super) bazelrc_aspect_repos: BTreeSet<String>,
    pub(super) bazelrc_flag_labels: Vec<(String, String)>,
    pub(super) bazelrc_repos: BTreeSet<String>,
    pub(super) extensions: Vec<ExtensionClosure>,
    pub(super) graph: LoadGraph<'a>,
    pub(super) input_repos: BTreeSet<String>,
    pub(super) loaders: BTreeMap<String, Vec<String>>,
    pub(super) module_repos: Option<BTreeSet<String>>,
    pub(super) packages: BTreeMap<String, String>,
    pub(super) platform_inputs: BTreeSet<String>,
    pub(super) toolchain_inputs: BTreeSet<String>,
}

impl ImpactGraph<'_> {
    pub(super) fn aspects_using_repos_of(
        &self,
        extensions: &[&ExtensionClosure],
    ) -> BTreeSet<String> {
        let closed: BTreeSet<&String> = self
            .aspect_closures
            .iter()
            .flat_map(|entry| &entry.labels)
            .collect();
        let mut aspects: BTreeSet<String> = self
            .aspects
            .iter()
            .filter(|label| !closed.contains(label))
            .cloned()
            .collect();
        for extension in extensions.iter().filter(|extension| extension.aspect) {
            let Some(name) = extension.name.as_ref() else {
                continue;
            };
            for entry in &self.aspect_closures {
                if computed_matches(&entry.computed, &extension.imports)
                    || entry
                        .repos
                        .iter()
                        .any(|repo| extension_repo(name, &extension.imports, repo))
                {
                    aspects.extend(entry.labels.iter().cloned());
                }
            }
        }
        aspects
    }

    pub(super) fn aspects_whose(
        &self,
        uses: impl Fn(&BTreeSet<String>) -> bool,
    ) -> BTreeSet<String> {
        self.aspect_closures
            .iter()
            .filter(|entry| uses(&entry.inputs))
            .flat_map(|entry| entry.labels.iter().cloned())
            .collect()
    }

    pub(super) fn effect(
        &self,
        extensions: &[&ExtensionClosure],
        packages: BTreeSet<String>,
        aspect: Option<(String, BTreeSet<String>)>,
    ) -> BzlImpact {
        let names: BTreeSet<String> = extensions
            .iter()
            .filter_map(|extension| extension.name.clone())
            .collect();
        let from_extension = extensions
            .iter()
            .filter(|extension| extension.aspect)
            .find_map(|extension| extension.name.as_ref())
            .map(|name| {
                (
                    format!("aspects use repos of module extension {name}"),
                    self.aspects_using_repos_of(extensions),
                )
            });
        let aspect_reason = match (aspect, from_extension) {
            (Some((reason, mut aspects)), Some((extension_reason, every))) => {
                aspects.extend(every);
                Some((format!("{reason}; {extension_reason}"), aspects))
            }
            (found, fallback) => found.or(fallback),
        };
        let (extension_names, all_packages) = self.with_extensions(names, packages);
        match aspect_reason {
            Some((reason, aspects)) => BzlImpact::Aspect {
                reason,
                aspects,
                names: extension_names,
                packages: all_packages,
            },
            None if extension_names.is_empty() => BzlImpact::Packages(all_packages),
            None => BzlImpact::Extensions {
                names: extension_names,
                packages: all_packages,
            },
        }
    }

    pub(super) fn extensions_using(
        &self,
        uses: impl Fn(&BTreeSet<String>) -> bool,
    ) -> Option<Vec<&ExtensionClosure>> {
        self.extensions
            .iter()
            .filter(|extension| uses(&extension.inputs))
            .map(|extension| {
                (extension.name.is_some() && !uses(&extension.global)).then_some(extension)
            })
            .collect()
    }

    pub(super) fn loading_packages(&self, starts: Vec<&str>) -> BTreeSet<String> {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut pending = starts;
        let mut selected = BTreeSet::new();
        while let Some(rel) = pending.pop() {
            if !seen.insert(rel) {
                continue;
            }
            if let Some(package) = self.packages.get(rel) {
                let _inserted = selected.insert(format!("//{package}:all"));
            }
            if let Some(from) = self.loaders.get(rel) {
                pending.extend(from.iter().map(String::as_str));
            }
        }
        selected
    }

    pub(super) fn loads_repo(&self, inputs: &BTreeSet<String>, repo: &str) -> bool {
        inputs.iter().any(|rel| {
            self.graph
                .external
                .get(rel)
                .is_some_and(|repos| repos.iter().any(|name| repo_matches(name, repo)))
        })
    }

    pub(super) fn with_extensions(
        &self,
        names: BTreeSet<String>,
        mut packages: BTreeSet<String>,
    ) -> (BTreeSet<String>, BTreeSet<String>) {
        if names.is_empty() {
            return (names, packages);
        }
        let starts = self
            .graph
            .external
            .iter()
            .filter(|entry| {
                entry.1.iter().any(|repo| {
                    self.extensions.iter().any(|extension| {
                        extension.name.as_ref().is_some_and(|name| {
                            names.contains(name) && extension_repo(name, &extension.imports, repo)
                        })
                    })
                })
            })
            .map(|entry| entry.0.as_str())
            .collect();
        packages.extend(self.loading_packages(starts));
        (names, packages)
    }
}

/// Bzl impact, widening a file to every aspect whose aspect file loads it.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn bzl_impact(
    workspace: &Path,
    changed_bzl: &[String],
    aspect_labels: &[String],
) -> Result<BTreeMap<String, BzlImpact>, DxError> {
    impact_of(workspace, changed_bzl, aspect_labels, false)
}

/// Bzl impact when changed repos are compared one by one.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn compared_bzl_impact(
    workspace: &Path,
    changed_bzl: &[String],
    aspect_labels: &[String],
) -> Result<BTreeMap<String, BzlImpact>, DxError> {
    impact_of(workspace, changed_bzl, aspect_labels, true)
}

fn impact_of(
    workspace: &Path,
    changed_bzl: &[String],
    aspect_labels: &[String],
    compared: bool,
) -> Result<BTreeMap<String, BzlImpact>, DxError> {
    let graph = impact_graph(workspace, aspect_labels)?;
    let mut impact = BTreeMap::new();
    for path in changed_bzl {
        let matched = match graph.extensions_using(|inputs| inputs.contains(path)) {
            Some(matched) => matched,
            None if compared => graph
                .extensions
                .iter()
                .filter(|extension| {
                    extension.name.is_some()
                        && extension.inputs.contains(path)
                        && !extension.global.contains(path)
                })
                .collect(),
            None => {
                let _inserted = impact.insert(
                    path.clone(),
                    BzlImpact::Global(format!("module extension input {path}")),
                );
                continue;
            }
        };
        let effect = if !compared && graph.toolchain_inputs.contains(path) {
            BzlImpact::Global(format!("toolchain input {path}"))
        } else if compared && graph.platform_inputs.contains(path) {
            BzlImpact::Global(format!("platform input {path}"))
        } else if graph.bazelrc_aspect_inputs.contains(path) {
            BzlImpact::Global(format!("bazelrc aspect input {path}"))
        } else {
            graph.effect(
                &matched,
                graph.loading_packages(vec![path.as_str()]),
                graph
                    .aspect_inputs
                    .contains(path)
                    .then(|| graph.aspects_whose(|inputs| inputs.contains(path)))
                    .map(|users| (format!("aspect input {path}"), users)),
            )
        };
        let _inserted = impact.insert(path.clone(), effect);
    }
    Ok(impact)
}

/// Repo impact.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn repo_impact(
    workspace: &Path,
    repos: &[String],
    aspect_labels: &[String],
) -> Result<BTreeMap<String, BzlImpact>, DxError> {
    let graph = impact_graph(workspace, aspect_labels)?;
    let mut impact = BTreeMap::new();
    for repo in repos {
        let Some(extensions) = graph.extensions_using(|inputs| graph.loads_repo(inputs, repo))
        else {
            let _inserted = impact.insert(
                repo.clone(),
                BzlImpact::Global(format!("module extension input loads @{repo}")),
            );
            continue;
        };
        let named = |names: &BTreeSet<String>| names.iter().any(|name| repo_matches(name, repo));
        let effect = if graph.loads_repo(&graph.bazelrc_aspect_inputs, repo) {
            BzlImpact::Global(format!("bazelrc aspect loads @{repo}"))
        } else if named(&graph.bazelrc_aspect_repos) {
            BzlImpact::Global(format!("bazelrc aspect attribute names @{repo}"))
        } else if graph.loads_repo(&graph.toolchain_inputs, repo) {
            BzlImpact::Global(format!("toolchain input loads @{repo}"))
        } else if named(&graph.input_repos) {
            BzlImpact::Global(format!("module extension or toolchain input names @{repo}"))
        } else if graph.module_repos.as_ref().is_none_or(named) {
            BzlImpact::Global(format!("MODULE.bazel call names @{repo}"))
        } else if named(&graph.bazelrc_repos) {
            BzlImpact::Global(format!("bazelrc names @{repo}"))
        } else {
            let mut loading = graph.aspects_whose(|inputs| graph.loads_repo(inputs, repo));
            loading.extend(
                graph
                    .aspects
                    .iter()
                    .filter(|label| repo_of(label).is_some_and(|name| repo_matches(name, repo)))
                    .cloned(),
            );
            let aspect = if loading.is_empty() {
                named(&graph.aspect_repos).then(|| {
                    (
                        format!("aspect attribute names @{repo}"),
                        graph.aspects.iter().cloned().collect(),
                    )
                })
            } else {
                Some((format!("aspect loads @{repo}"), loading))
            };
            let starts = graph
                .graph
                .external
                .iter()
                .filter(|entry| entry.1.iter().any(|name| repo_matches(name, repo)))
                .map(|(rel, _)| rel.as_str())
                .collect();
            graph.effect(&extensions, graph.loading_packages(starts), aspect)
        };
        let _inserted = impact.insert(repo.clone(), effect);
    }
    Ok(impact)
}

pub(super) fn aspect_file(aspect: &str) -> &str {
    aspect.split('%').next().unwrap_or(aspect)
}
