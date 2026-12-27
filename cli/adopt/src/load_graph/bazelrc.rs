use alloc::collections::BTreeSet;
use dx_error::DxError;
use std::fs;
use std::path::Path;

use super::labels::main_repo_label;
use super::module_roots::main_repo_names;
use super::source::read;

fn bazelrc_flags(workspace: &Path) -> Result<Vec<(String, String)>, DxError> {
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
    let mut flags = Vec::new();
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
            for (index, word) in words.iter().enumerate() {
                let Some(flag) = word.strip_prefix("--") else {
                    continue;
                };
                let (name, value) = flag
                    .split_once('=')
                    .unwrap_or_else(|| (flag, words.get(index + 1).copied().unwrap_or_default()));
                flags.push((name.to_owned(), value.to_owned()));
            }
        }
    }
    Ok(flags)
}

#[inline]
pub fn bazelrc_flag_labels(workspace: &Path) -> Result<Vec<String>, DxError> {
    Ok(bazelrc_flags(workspace)?
        .iter()
        .flat_map(|(_, value)| value.split(','))
        .map(|item| item.trim_matches(|ch| ch == '"' || ch == '\''))
        .filter(|item| item.starts_with("//") || item.starts_with('@'))
        .map(str::to_owned)
        .collect())
}

pub(crate) fn bazelrc_flag_names(workspace: &Path) -> Result<BTreeSet<String>, DxError> {
    Ok(bazelrc_flags(workspace)?
        .into_iter()
        .map(|(name, _)| name)
        .collect())
}

#[inline]
pub fn bazelrc_flag_targets(workspace: &Path) -> Result<BTreeSet<String>, DxError> {
    let names = main_repo_names(workspace)?;
    Ok(bazelrc_flag_labels(workspace)?
        .iter()
        .filter_map(|label| main_repo_label(label, &names))
        .collect())
}
