use crate::{BazelHead, Runner};
use std::io;
use std::path::Path;

pub const ROOT_LOCK: &str = "MODULE.bazel.lock";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootLock {
    Absent,
    Unchanged,
    Rewritten,
}

#[must_use]
pub fn argv(head: &BazelHead) -> Vec<String> {
    let mut argv = head.argv("mod");
    argv.extend(["deps".to_owned(), "--lockfile_mode=update".to_owned()]);
    argv
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

pub fn refresh(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<RootLock, String> {
    let path = workspace.join(ROOT_LOCK);
    let Some(before) = read(&path)? else {
        return Ok(RootLock::Absent);
    };
    let argv = argv(head);
    let status = runner
        .run(&argv, workspace, &[])
        .map_err(|error| format!("cannot run `{}`: {error}", argv.join(" ")))?;
    if status.code != Some(0) {
        return Err(format!(
            "`{}` {}",
            argv.join(" "),
            status.code.map_or_else(
                || "was stopped by a signal".to_owned(),
                |code| format!("exited {code}")
            )
        ));
    }
    Ok(if read(&path)?.as_deref() == Some(before.as_slice()) {
        RootLock::Unchanged
    } else {
        RootLock::Rewritten
    })
}

#[cfg(test)]
#[path = "root_lock_tests.rs"]
mod root_lock_tests;
