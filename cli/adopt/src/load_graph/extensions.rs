use alloc::collections::{BTreeMap, BTreeSet};
use core::slice;
use dx_error::DxError;
use dx_module_bazel::Call;

use super::creators;
use super::graph::LoadGraph;
use super::labels::names_repo;
use super::module_roots::ExtensionRoot;
use super::prefixes::computed_matches;

pub(super) struct ExtensionClosure {
    pub(super) aspect: bool,
    pub(super) global: BTreeSet<String>,
    pub(super) imports: BTreeSet<String>,
    pub(super) inputs: BTreeSet<String>,
    pub(super) name: Option<String>,
}

pub(super) struct ExtensionSlice {
    pub(super) creators: Option<Vec<creators::Creator>>,
    pub(super) inputs: BTreeSet<String>,
}

pub(super) fn extension_slices(
    graph: &LoadGraph<'_>,
    roots: &[ExtensionRoot],
) -> Result<Vec<ExtensionSlice>, DxError> {
    let mut tags: BTreeMap<(&str, &str), BTreeMap<String, Vec<&Call>>> = BTreeMap::new();
    for root in roots {
        let Some(symbol) = root.symbol.as_ref() else {
            continue;
        };
        let classes = tags
            .entry((root.rel.as_str(), symbol.as_str()))
            .or_default();
        for call in &root.tags {
            if let Some((_, class)) = call.name.split_once('.') {
                classes.entry(class.to_owned()).or_default().push(call);
            }
        }
    }
    let empty = BTreeMap::new();
    roots
        .iter()
        .map(|root| {
            let Some(symbol) = root.symbol.as_ref() else {
                return Ok(ExtensionSlice {
                    creators: None,
                    inputs: graph.closure(slice::from_ref(&root.rel)),
                });
            };
            let classes = tags
                .get(&(root.rel.as_str(), symbol.as_str()))
                .unwrap_or(&empty);
            let creators = creators::Creators::new(graph, classes).extension(
                &root.rel,
                &root.package,
                symbol,
            )?;
            let inputs = match creators.as_ref() {
                Some(found) => found
                    .iter()
                    .flat_map(|creator| creator.files.iter().cloned())
                    .collect(),
                None => graph.symbol_closure(&root.rel, &root.package, symbol)?,
            };
            Ok(ExtensionSlice { creators, inputs })
        })
        .collect()
}

pub(super) fn extension_closures(
    graph: &LoadGraph<'_>,
    roots: Vec<ExtensionRoot>,
    slices: Vec<ExtensionSlice>,
    global_repos: &BTreeSet<String>,
    aspect_repos: &BTreeSet<String>,
    computed_prefixes: &BTreeSet<String>,
    named: bool,
) -> Result<Vec<ExtensionClosure>, DxError> {
    roots
        .into_iter()
        .zip(slices)
        .map(|(root, slice)| {
            let makes = |repos: &BTreeSet<String>, name: &str| {
                repos
                    .iter()
                    .any(|repo| extension_repo(name, &root.imports, repo))
            };
            let global = match &root.name {
                Some(name) if makes(global_repos, name) => {
                    global_inputs(graph, &root, name, global_repos, slice.creators.as_deref())?
                        .unwrap_or_else(|| slice.inputs.clone())
                }
                _ => BTreeSet::new(),
            };
            Ok(ExtensionClosure {
                aspect: computed_matches(computed_prefixes, &root.imports)
                    || root
                        .name
                        .as_ref()
                        .is_some_and(|name| makes(aspect_repos, name)),
                global,
                imports: root.imports,
                inputs: slice.inputs,
                name: root.name.clone().filter(|_| named),
            })
        })
        .collect()
}

pub(super) fn global_inputs(
    graph: &LoadGraph<'_>,
    root: &ExtensionRoot,
    name: &str,
    global_repos: &BTreeSet<String>,
    slice_creators: Option<&[creators::Creator]>,
) -> Result<Option<BTreeSet<String>>, DxError> {
    let Some(creators) = slice_creators else {
        return Ok(None);
    };
    if root.aliased {
        return Ok(None);
    }
    let global_names: BTreeSet<&str> = global_repos
        .iter()
        .filter(|repo| extension_repo(name, &root.imports, repo))
        .map(|repo| {
            repo.rsplit_once('+')
                .map_or(repo.as_str(), |(_, internal)| internal)
        })
        .collect();
    let mut global: Vec<bool> = creators
        .iter()
        .map(|creator| {
            creator.names.as_ref().is_none_or(|names| {
                names
                    .iter()
                    .any(|candidate| global_names.contains(candidate.as_str()))
            })
        })
        .collect();
    loop {
        let mut files = BTreeSet::new();
        for (creator, _) in creators.iter().zip(&global).filter(|pair| *pair.1) {
            files.extend(creator.files.iter().cloned());
        }
        let mut named = BTreeSet::new();
        for rel in &files {
            named.extend(graph.literals_in(rel)?.iter().cloned());
        }
        let mut changed = false;
        for (creator, flag) in creators.iter().zip(global.iter_mut()) {
            if *flag {
                continue;
            }
            let creator_names = creator.names.iter().flatten();
            if creator_names
                .into_iter()
                .any(|repo| names_repo(&named, repo))
            {
                *flag = true;
                changed = true;
            }
        }
        if !changed {
            return Ok(Some(files));
        }
    }
}

pub(super) fn extension_repo(name: &str, imports: &BTreeSet<String>, repo: &str) -> bool {
    imports.contains(repo)
        || repo
            .strip_prefix('+')
            .and_then(|rest| rest.strip_prefix(name))
            .map(|rest| rest.trim_start_matches(|ch: char| ch.is_ascii_digit()))
            .is_some_and(|rest| rest.starts_with('+'))
}
