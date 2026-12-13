use alloc::collections::{BTreeMap, BTreeSet};
use core::slice;
use dx_error::DxError;
use dx_path::label::repo_of;
use std::path::Path;

use super::bazelrc::bazelrc_roots;
use super::build_files::build_files;
use super::extensions::{extension_closures, extension_slices};
use super::graph::{LoadGraph, Parsed, loaders_of};
use super::impact::{AspectClosure, ImpactGraph, aspect_file};
use super::labels::{label_path, repo_literals};
use super::module_roots::module_roots;
use super::prefixes::{computed_matches, computed_repo_prefixes, loads_ours, named_repos};
use super::source::read;
use super::toolchains::toolchain_build_roots;

pub(super) fn impact_graph<'a>(
    workspace: &'a Path,
    aspect_labels: &[String],
) -> Result<ImpactGraph<'a>, DxError> {
    let roots = module_roots(workspace)?;
    let module_repos = (!roots.passes_computed).then(|| roots.referenced.clone());
    let mut graph = LoadGraph {
        workspace,
        names: roots.names.clone(),
        loads: BTreeMap::new(),
        external: BTreeMap::new(),
        parsed: Parsed::default(),
    };
    for root in &roots.extensions {
        graph.add(&root.rel, &root.package)?;
    }
    let mut aspect_roots = Vec::new();
    let mut aspect_files = Vec::new();
    let bazelrc = bazelrc_roots(workspace)?;
    let mut aspects = aspect_labels.to_vec();
    aspects.extend(bazelrc.aspects.iter().cloned());
    let mut global_repos = roots.referenced.clone();
    global_repos.extend(bazelrc.repos.iter().cloned());
    global_repos.extend(
        bazelrc
            .aspects
            .iter()
            .chain(roots.toolchains.iter().map(|entry| &entry.0))
            .chain(&bazelrc.toolchains)
            .filter_map(|label| repo_of(label.trim_start_matches('-')))
            .map(str::to_owned),
    );
    for aspect in &aspects {
        if let Some((rel, package)) = label_path(aspect_file(aspect), "", &roots.names) {
            graph.add(&rel, &package)?;
            aspect_files.push((aspect.clone(), rel.clone()));
            aspect_roots.push(rel);
        }
    }
    let builds = build_files(workspace)?;
    for entry in &builds {
        let (rel, package) = (&entry.0, &entry.1);
        graph.add(rel, package)?;
    }
    let toolchain_roots = toolchain_build_roots(&mut graph, &roots, &bazelrc, &builds, false)?;
    let platform_roots = toolchain_build_roots(&mut graph, &roots, &bazelrc, &builds, true)?;
    let aspect_inputs = graph.closure(&aspect_roots);
    let mut labels_by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (label, rel) in aspect_files {
        let _inserted = labels_by_file.entry(rel).or_default().insert(label);
    }
    let aspect_closures: Vec<AspectClosure> = labels_by_file
        .into_iter()
        .map(|(rel, labels)| {
            let inputs = graph.closure(slice::from_ref(&rel));
            let mut repos = named_repos(&graph, &inputs)?;
            repos.extend(
                labels
                    .iter()
                    .filter_map(|label| repo_of(label))
                    .map(str::to_owned),
            );
            repos.extend(
                inputs
                    .iter()
                    .filter_map(|input| graph.external.get(input))
                    .flatten()
                    .cloned(),
            );
            let mut computed = computed_repo_prefixes(&graph, &inputs)?;
            if loads_ours(&graph, &inputs, &roots.extensions) {
                let _inserted = computed.insert(String::new());
            }
            Ok(AspectClosure {
                computed,
                inputs,
                labels,
                repos,
            })
        })
        .collect::<Result<_, DxError>>()?;
    let computed_prefixes: BTreeSet<String> = aspect_closures
        .iter()
        .flat_map(|entry| entry.computed.iter().cloned())
        .collect();
    let bazelrc_aspect_roots: Vec<String> = bazelrc
        .aspects
        .iter()
        .filter_map(|aspect| label_path(aspect_file(aspect), "", &graph.names))
        .map(|(rel, _)| rel)
        .collect();
    let bazelrc_aspect_inputs = graph.closure(&bazelrc_aspect_roots);
    let aspect_repos = named_repos(&graph, &aspect_inputs)?;
    let bazelrc_aspect_repos = named_repos(&graph, &bazelrc_aspect_inputs)?;
    global_repos.extend(bazelrc_aspect_repos.iter().cloned());
    let mut bazelrc_computed = computed_repo_prefixes(&graph, &bazelrc_aspect_inputs)?;
    if loads_ours(&graph, &bazelrc_aspect_inputs, &roots.extensions) {
        let _inserted = bazelrc_computed.insert(String::new());
    }
    global_repos.extend(
        roots
            .extensions
            .iter()
            .filter(|root| computed_matches(&bazelrc_computed, &root.imports))
            .flat_map(|root| root.imports.iter().cloned()),
    );
    let mut aspect_used_repos = aspect_repos.clone();
    aspect_used_repos.extend(
        aspects
            .iter()
            .filter_map(|label| repo_of(label))
            .map(str::to_owned),
    );
    aspect_used_repos.extend(
        aspect_inputs
            .iter()
            .filter_map(|rel| graph.external.get(rel))
            .flatten()
            .cloned(),
    );
    let toolchain_inputs = graph.closure(&toolchain_roots);
    let platform_inputs = graph.closure(&platform_roots);
    let slices = extension_slices(&graph, &roots.extensions)?;
    let closures: Vec<BTreeSet<String>> = slices.iter().map(|slice| slice.inputs.clone()).collect();
    let input_repos = input_repos_of(
        workspace,
        &graph,
        closures.iter().flatten().chain(&toolchain_inputs),
    )?;
    global_repos.extend(
        closures
            .iter()
            .flatten()
            .chain(&bazelrc_aspect_inputs)
            .chain(&toolchain_inputs)
            .filter_map(|rel| graph.external.get(rel))
            .flatten()
            .cloned(),
    );
    let extensions = extension_closures(
        &graph,
        roots.extensions,
        slices,
        &global_repos,
        &aspect_used_repos,
        &computed_prefixes,
        module_repos.is_some(),
    )?;
    let loaders = loaders_of(&graph);
    let packages = builds.into_iter().collect();
    Ok(ImpactGraph {
        aspect_closures,
        aspect_inputs,
        aspect_repos,
        aspects,
        bazelrc_aspect_inputs,
        bazelrc_aspect_repos,
        bazelrc_flag_labels: bazelrc.flag_labels,
        bazelrc_repos: bazelrc.repos,
        extensions,
        graph,
        input_repos,
        loaders,
        module_repos,
        packages,
        platform_inputs,
        toolchain_inputs,
    })
}

pub(super) fn input_repos_of<'a>(
    workspace: &Path,
    graph: &LoadGraph<'_>,
    inputs: impl Iterator<Item = &'a String>,
) -> Result<BTreeSet<String>, DxError> {
    let mut repos = BTreeSet::new();
    for rel in inputs {
        let Some(text) = read(workspace, rel)? else {
            continue;
        };
        repos.extend(
            repo_literals(&text, &graph.names)
                .map_err(|error| DxError::failure(format!("{rel}: {error}")))?,
        );
    }
    Ok(repos)
}
