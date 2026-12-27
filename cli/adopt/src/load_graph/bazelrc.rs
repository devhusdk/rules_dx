use alloc::collections::BTreeSet;
use dx_error::DxError;
use std::fs;
use std::path::Path;

use super::labels::main_repo_label;
use super::module_roots::main_repo_names;
use super::source::read;

#[inline]
pub fn bazelrc_flag_labels(workspace: &Path) -> Result<Vec<String>, DxError> {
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
    let mut labels: Vec<String> = Vec::new();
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
                let value = match flag.split_once('=') {
                    Some((_, value)) => value,
                    None => match words.get(index + 1) {
                        Some(value) => *value,
                        None => continue,
                    },
                };
                labels.extend(
                    value
                        .split(',')
                        .map(|item| item.trim_matches(|ch| ch == '"' || ch == '\''))
                        .filter(|item| item.starts_with("//") || item.starts_with('@'))
                        .map(str::to_owned),
                );
            }
        }
    }
    Ok(labels)
}

#[inline]
pub fn bazelrc_flag_targets(workspace: &Path) -> Result<BTreeSet<String>, DxError> {
    let names = main_repo_names(workspace)?;
    Ok(bazelrc_flag_labels(workspace)?
        .iter()
        .filter_map(|label| main_repo_label(label, &names))
        .collect())
}
