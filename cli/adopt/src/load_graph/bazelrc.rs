use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::DxError;
use dx_path::label::repo_of;
use std::fs;
use std::path::Path;

use super::labels::main_repo_label;
use super::module_roots::main_repo_names;
use super::source::read;

pub(super) struct BazelrcRoots {
    pub(super) aspects: Vec<String>,
    pub(super) flag_labels: Vec<(String, String)>,
    pub(super) platforms: BTreeSet<String>,
    pub(super) repos: BTreeSet<String>,
    pub(super) toolchains: Vec<String>,
}

pub(super) fn bazelrc_roots(workspace: &Path) -> Result<BazelrcRoots, DxError> {
    let mut pending: Vec<String> = Vec::new();
    let entries = fs::read_dir(workspace)
        .map_err(|error| DxError::infra(format!("cannot read workspace: {error}")))?;
    for item in entries {
        let entry =
            item.map_err(|error| DxError::infra(format!("cannot read workspace: {error}")))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(".bazelrc") && workspace.join(&name).is_file() {
            pending.push(name);
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut aliases: BTreeMap<String, String> = BTreeMap::new();
    let mut roots = BazelrcRoots {
        aspects: Vec::new(),
        toolchains: Vec::new(),
        platforms: BTreeSet::new(),
        repos: BTreeSet::new(),
        flag_labels: Vec::new(),
    };
    while let Some(rel) = pending.pop() {
        if !seen.insert(rel.clone()) {
            continue;
        }
        let Some(text) = read(workspace, &rel)? else {
            continue;
        };
        for raw in text.lines() {
            let code = raw.split('#').next().unwrap_or_default();
            let words: Vec<&str> = code.split_whitespace().collect();
            if let [verb, path] = words[..]
                && matches!(verb, "import" | "try-import")
            {
                if let Some(rest) = path.strip_prefix("%workspace%/") {
                    pending.push(rest.to_owned());
                }
                continue;
            }
            for word in words.iter().skip(1) {
                let bare = word.strip_prefix("--").unwrap_or(word);
                let named = bare
                    .split(['=', ','])
                    .map(|item| item.trim_matches(|ch| ch == '"' || ch == '\''))
                    .filter_map(repo_of)
                    .filter(|repo| !repo.is_empty())
                    .map(str::to_owned);
                roots.repos.extend(named);
            }
            for (index, word) in words.iter().enumerate() {
                let Some(flag) = word.strip_prefix("--") else {
                    continue;
                };
                let (name, value) = match flag.split_once('=') {
                    Some(pair) => pair,
                    None => match words.get(index + 1) {
                        Some(value) => (flag, *value),
                        None => continue,
                    },
                };
                if name == "flag_alias"
                    && let Some((alias, setting)) = value.split_once('=')
                {
                    let _previous = aliases.insert(alias.to_owned(), setting.to_owned());
                }
                roots.flag_labels.extend(
                    value
                        .split(',')
                        .map(|item| item.trim_matches(|ch| ch == '"' || ch == '\''))
                        .filter(|item| item.starts_with("//") || item.starts_with('@'))
                        .map(|item| (name.to_owned(), item.to_owned())),
                );
                let list = match name {
                    "aspects" => &mut roots.aspects,
                    "extra_toolchains"
                    | "extra_execution_platforms"
                    | "platforms"
                    | "host_platform" => &mut roots.toolchains,
                    _ => continue,
                };
                let items: Vec<String> = value
                    .split(',')
                    .map(|item| item.trim_matches(|ch| ch == '"' || ch == '\''))
                    .filter(|item| !item.is_empty())
                    .map(str::to_owned)
                    .collect();
                list.extend(items.iter().cloned());
                if matches!(
                    name,
                    "extra_execution_platforms" | "platforms" | "host_platform"
                ) {
                    roots.platforms.extend(items);
                }
            }
        }
    }
    for entry in &mut roots.flag_labels {
        if let Some(setting) = aliases.get(&entry.0) {
            entry.0.clone_from(setting);
        }
    }
    Ok(roots)
}

/// Returns the targets named by label flags in the workspace's rc files.
///
/// # Errors
///
/// Fails when an rc file or `MODULE.bazel` cannot be read.
#[inline]
pub fn bazelrc_flag_targets(workspace: &Path) -> Result<BTreeSet<String>, DxError> {
    let names = main_repo_names(workspace)?;
    Ok(bazelrc_roots(workspace)?
        .flag_labels
        .iter()
        .filter_map(|entry| main_repo_label(&entry.1, &names))
        .collect())
}
