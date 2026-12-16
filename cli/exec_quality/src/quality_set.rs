use std::fs;
use std::path::{Path, PathBuf};

use dx_plan::args::{Command, Invocation};
use dx_plan::plan::{QUALITY_SET_ENV, bundles};
use dx_worktree::pool::Pool;

fn path(workspace: &Path) -> PathBuf {
    dx_path::state::local_dir(workspace).join(dx_path::state::QUALITY_SET)
}

fn pool_path(workspace: &Path) -> Option<PathBuf> {
    Pool::open_slot(workspace).map(|pool| path(&pool.base))
}

fn prefix() -> String {
    format!("--repo_env={QUALITY_SET_ENV}=")
}

fn read_set(file: &Path) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    let families = text.trim();
    (!families.is_empty() && !families.contains(char::is_whitespace)).then(|| families.to_owned())
}

fn pooled_set(workspace: &Path) -> Option<String> {
    let families = read_set(&pool_path(workspace)?)?;
    let known = bundles(&[Command::Format, Command::Lint, Command::Typecheck], None).families;
    families
        .split(',')
        .all(|id| known.iter().any(|family| family == id))
        .then_some(families)
}

/// Prepends the set of the last quality build of this checkout, or of its pool when it has none.
#[inline]
pub fn carry_remembered(invocation: &mut Invocation, workspace: &Path) {
    if !matches!(
        invocation.command,
        Command::Check | Command::Lint | Command::Typecheck | Command::Format
    ) {
        return;
    }
    let Some(families) = read_set(&path(workspace)).or_else(|| pooled_set(workspace)) else {
        return;
    };
    invocation
        .bazel_options
        .insert(0, format!("{}{families}", prefix()));
}

pub(crate) fn remember(workspace: &Path, argv: &[String]) {
    let prefix = prefix();
    let Some(families) = argv.iter().rev().find_map(|arg| arg.strip_prefix(&prefix)) else {
        return;
    };
    let text = format!("{families}\n");
    for file in [Some(path(workspace)), pool_path(workspace)]
        .into_iter()
        .flatten()
    {
        drop(dx_atomic_fs::write_scratch(&file, text.as_bytes()));
    }
}

#[cfg(test)]
#[path = "quality_set_tests.rs"]
mod tests;
