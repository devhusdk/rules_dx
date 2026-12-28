use crate::audit_locks::no_dependency_sets;
use crate::audit_unchecked::Unchecked;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::{Ecosystem, Registry, ResolvedSet, Selectors, split_selectors};
use dx_audit::DEFAULT_SCOPE;
use dx_exec_core::failure::Failure;
use dx_exec_core::lock_scope::{LockScope, LockScopeError, lock_scope};
use dx_module_bazel::MODULE_BAZEL;
use dx_plan::args::Command;
use dx_plan::plan::rules_dx_repo;
use dx_plan::resolve::{QueryRunner, ResolveError};
use dx_process::root_lock::ROOT_LOCK;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub(crate) fn choose_lock_files<'registry>(
    command: Command,
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    registry: &'registry Registry,
    scopes: &[String],
    has_modules: bool,
) -> Result<LockScope<'registry>, Failure> {
    let has_no_sets = registry.sets.is_empty();
    let selectors =
        split_selectors(registry, scopes).map_err(|error| Failure::dependency_sets(&error))?;
    if let Some((set, packages)) = selectors.packages.first_key_value() {
        return Err(Failure::invalid_arguments(&format!(
            "dx {} checks whole dependency sets: pass {set}, not {set}:{}",
            command.name(),
            packages.join(&format!(" {set}:"))
        )));
    }
    if has_no_sets && !has_modules && selectors == Selectors::default() {
        return Err(Failure::invalid_arguments(&no_dependency_sets(
            rules_dx_repo(),
        )));
    }
    lock_scope(tree, runner, startup_options, registry, selectors).map_err(|error| match error {
        LockScopeError::Scope { error: cause, .. }
            if has_no_sets && matches!(*cause, ResolveError::PathNotFound { .. }) =>
        {
            Failure::invalid_arguments(&no_dependency_sets(rules_dx_repo()))
        }
        other => Failure::lock_scope(&other),
    })
}

pub(crate) fn module_set(
    command: Command,
    workspace: &Path,
    registry: &Registry,
    scopes: &[String],
) -> Option<ResolvedSet> {
    let asks_for_modules = scopes
        .iter()
        .any(|scope| [DEFAULT_SCOPE, MODULE_BAZEL, ROOT_LOCK].contains(&scope.as_str()));
    if !matches!(command, Command::Security | Command::License) || !asks_for_modules {
        return None;
    }
    if !may_select_modules(&workspace.join(ROOT_LOCK)) {
        return None;
    }
    let taken = |name: &str| registry.sets.iter().any(|set| set.name == name);
    let name = ["bazel", "bazel-modules"]
        .into_iter()
        .find(|name| !taken(name))?;
    Some(ResolvedSet {
        dir: ".".to_owned(),
        ecosystem: Ecosystem::Bazel,
        locks: vec![ROOT_LOCK.to_owned()],
        manifests: vec![MODULE_BAZEL.to_owned()],
        name: name.to_owned(),
        repository: None,
        unread: None,
    })
}

fn may_select_modules(lock: &Path) -> bool {
    match fs::read_to_string(lock) {
        Err(error) => error.kind() != ErrorKind::NotFound,
        Ok(text) => serde_json::from_str::<serde_json::Value>(&text).map_or(true, |found| {
            found
                .get("registryFileHashes")
                .and_then(serde_json::Value::as_object)
                .is_some_and(|hashes| !hashes.is_empty())
        }),
    }
}

pub(crate) fn note_gaps(chosen: &LockScope<'_>, unchecked: &mut Unchecked) {
    for scope in &chosen.empty_scopes {
        unchecked.add_empty_scope(scope);
    }
    for folder in &chosen.excluded {
        unchecked.add_excluded(folder);
    }
    for target in &chosen.lockless {
        unchecked.add_lockless(target);
    }
    for unlocked in &chosen.unlocked {
        unchecked.add_unowned(
            &unlocked.repository,
            &format!("used by {}", unlocked.target),
        );
    }
    for set in &chosen.unmapped {
        unchecked.add_unmapped(&set.name);
    }
    for unread in &chosen.unread {
        unchecked.add_unread(&unread.repository, &unread.target);
    }
    for set in &chosen.unused {
        unchecked.add_unselected(set);
    }
}

#[must_use]
#[inline]
pub fn scope_gaps(chosen: &LockScope<'_>) -> Option<String> {
    let mut unchecked = Unchecked::default();
    note_gaps(chosen, &mut unchecked);
    unchecked.note()
}

#[must_use]
#[inline]
pub fn lock_lines(chosen: &LockScope<'_>) -> Vec<String> {
    let asked = chosen.targets.join(" ");
    chosen
        .used
        .iter()
        .map(|used| {
            format!(
                "{asked} uses {} (set {}) through {}",
                used.set.locks.join(", "),
                used.set.name,
                used.target
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "audit_lock_files_tests.rs"]
mod tests;
