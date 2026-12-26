use crate::audit_unchecked::Unchecked;
use dx_adopt::dependency_sets::{DependencySet, Registry, ResolvedSet};
use dx_audit::DEFAULT_SCOPE;
use dx_exec_core::lock_files::{LockFilesError, lock_files};
use dx_module_bazel::label_path;
use dx_plan::resolve::QueryRunner;
use std::path::Path;

pub(crate) fn name_lock_files(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    registry: &Registry,
    selected: &[ResolvedSet],
    scopes: &[String],
    unchecked: &mut Unchecked,
) -> Result<Vec<String>, LockFilesError> {
    let labels: Vec<String> = scopes
        .iter()
        .filter(|scope| scope.starts_with("//") && *scope != DEFAULT_SCOPE)
        .cloned()
        .collect();
    if labels.is_empty() {
        return Ok(Vec::new());
    }
    let found = lock_files(workspace, runner, startup_options, registry, &labels)?;
    for scope in &found.empty_scopes {
        if !is_file_of_a_set(registry, scope) {
            unchecked.add_empty_scope(scope);
        }
    }
    let answered: Vec<&str> = labels
        .iter()
        .filter(|label| !found.empty_scopes.contains(label))
        .map(String::as_str)
        .collect();
    if answered.is_empty() {
        return Ok(Vec::new());
    }
    let mut lines = Vec::new();
    let asked = answered.join(" ");
    let is_selected = |set: &DependencySet| selected.iter().any(|run| run.name == set.name);
    if found.used.is_empty() {
        lines.push(format!("{asked} uses no lock file of a dependency set"));
    }
    for used in &found.used {
        if is_selected(used.set) {
            lines.push(format!(
                "{asked} uses {} (set {}) through {}",
                used.set.locks.join(", "),
                used.set.name,
                used.target
            ));
        } else {
            unchecked.add_unselected(used.set, &used.target);
        }
    }
    for unlocked in &found.unlocked {
        unchecked.add_unowned(
            &unlocked.repository,
            &format!("used by {}", unlocked.target),
        );
    }
    for set in found.unmapped {
        if !is_selected(set) {
            unchecked.add_unmapped(&set.name);
        }
    }
    for unread in &found.unread {
        unchecked.add_unread(&unread.repository, &unread.target);
    }
    Ok(lines)
}

fn is_file_of_a_set(registry: &Registry, scope: &str) -> bool {
    label_path(scope).is_ok_and(|path| {
        registry.sets.iter().any(|set| {
            set.locks
                .iter()
                .chain(&set.manifests)
                .any(|file| *file == path)
        })
    })
}

#[cfg(test)]
#[path = "audit_lock_files_tests.rs"]
mod tests;
