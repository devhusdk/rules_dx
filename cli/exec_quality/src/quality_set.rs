use std::fs;
use std::path::{Path, PathBuf};

use dx_plan::args::{Command, Invocation};
use dx_plan::plan::QUALITY_SET_ENV;

fn path(workspace: &Path) -> PathBuf {
    dx_path::state::local_dir(workspace).join(dx_path::state::QUALITY_SET)
}

fn prefix() -> String {
    format!("--repo_env={QUALITY_SET_ENV}=")
}

#[inline]
pub fn carry_remembered(invocation: &mut Invocation, workspace: &Path) {
    if !matches!(
        invocation.command,
        Command::Check | Command::Lint | Command::Typecheck | Command::Format
    ) {
        return;
    }
    let Ok(families) = fs::read_to_string(path(workspace)) else {
        return;
    };
    let families = families.trim();
    if families.is_empty() || families.contains(char::is_whitespace) {
        return;
    }
    invocation
        .bazel_options
        .insert(0, format!("{}{families}", prefix()));
}

pub(crate) fn remember(workspace: &Path, argv: &[String]) {
    let prefix = prefix();
    let Some(families) = argv.iter().rev().find_map(|arg| arg.strip_prefix(&prefix)) else {
        return;
    };
    drop(dx_atomic_fs::write_scratch(
        &path(workspace),
        format!("{families}\n").as_bytes(),
    ));
}
