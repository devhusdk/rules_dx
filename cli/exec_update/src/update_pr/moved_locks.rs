use super::pull_request::Git;
use alloc::collections::BTreeSet;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_error::DxError;
use dx_exec_audit::{lock_packages, version_files};
use dx_update::discover::Candidate;
use dx_update::moved::{Moves, Versions};
use dx_update::pr::{GroupPlan, lock_numstat};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub(super) fn moves(
    root: &Path,
    git: &Git<'_>,
    sha: &str,
    sets: &[ResolvedSet],
    group: &GroupPlan,
    numstat: &str,
) -> Result<Moves, DxError> {
    let mut found = Moves::default();
    let names: BTreeSet<&str> = group
        .items
        .iter()
        .map(|item| item.candidate.set.as_str())
        .collect();
    for set in sets.iter().filter(|set| names.contains(set.name.as_str())) {
        let files: Vec<String> = version_files(set).into_iter().cloned().collect();
        if lock_numstat(numstat, &files).is_empty() {
            continue;
        }
        let (mut before, mut after) = (Versions::new(), Versions::new());
        for rel in &files {
            let listed = git(&["ls-tree", "--name-only", sha, "--", rel])?;
            let old = if listed.trim().is_empty() {
                None
            } else {
                Some(git(&["show", &format!("{sha}:{rel}")])?)
            };
            let new = match fs::read_to_string(root.join(rel)) {
                Ok(text) => Some(text),
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Err(error) => return Err(DxError::failure(format!("reading {rel}: {error}"))),
            };
            for (text, versions) in [(old, &mut before), (new, &mut after)] {
                let Some(text) = text else {
                    continue;
                };
                let Ok(packages) = lock_packages(root, set.ecosystem, rel, &text) else {
                    found.unread.push(rel.clone());
                    break;
                };
                for package in packages {
                    let version = match package.revision {
                        Some(revision) => format!("{} rev {revision}", package.version),
                        None => package.version,
                    };
                    let _new = versions.entry(package.name).or_default().insert(version);
                }
            }
        }
        let chosen: Vec<&Candidate> = group
            .items
            .iter()
            .map(|item| &item.candidate)
            .filter(|candidate| candidate.set == set.name)
            .collect();
        if !found.unread.iter().any(|rel| files.contains(rel)) {
            found.compare(&set.name, &before, &after, &chosen);
        }
    }
    Ok(found)
}
