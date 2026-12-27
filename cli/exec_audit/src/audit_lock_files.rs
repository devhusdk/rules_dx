use crate::audit_locks::no_dependency_sets;
use crate::audit_unchecked::Unchecked;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::{Registry, Selectors, split_selectors};
use dx_exec_core::failure::Failure;
use dx_exec_core::lock_scope::{LockScope, LockScopeError, lock_scope};
use dx_plan::args::Command;
use dx_plan::plan::rules_dx_repo;
use dx_plan::resolve::{QueryRunner, ResolveError};

pub(crate) fn choose_lock_files<'registry>(
    command: Command,
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    registry: &'registry Registry,
    scopes: &[String],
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
    if has_no_sets && selectors == Selectors::default() {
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
