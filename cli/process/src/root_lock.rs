#[cfg(test)]
#[path = "root_lock_tests.rs"]
mod root_lock_tests;
use crate::runner::StopHold;
use crate::{BazelHead, Runner, rc};
use dx_error::ErrorKind;
use dx_process_core::capture;
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

pub const ROOT_LOCK: &str = "MODULE.bazel.lock";

pub const ROOT_MODULE: &str = "MODULE.bazel";

const EXTERNAL_DEPS_EXIT: i32 = 48;

const NEEDS_TIDY_EXIT: i32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RootLock {
    Absent,
    Rewritten,
    Unchanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Freshness {
    Absent,
    Current,
    Stale { code: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Tidiness {
    Absent,
    Stale { code: i32 },
    Tidied,
    Tidy,
    Untidy,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RefreshError {
    #[error("`{argv}` exited {code}")]
    Exited { argv: String, code: i32 },
    #[error(
        "{at} adds a --registry that is not the repository's own, and {ROOT_LOCK} would record it for everyone; list the registries this repository uses first in its .bazelrc, such as `{}`",
        dx_rc::CENTRAL_REGISTRY_LINE
    )]
    OutsideRegistry { at: String },
    #[error("cannot read {path}: {message}")]
    Read {
        kind: ErrorKind,
        message: String,
        path: String,
    },
    #[error("cannot restore {path}: {message}")]
    Restore { message: String, path: String },
    #[error("`{argv}` was stopped by a signal")]
    Signaled { argv: String },
    #[error("cannot run `{argv}`: {message}")]
    Spawn {
        argv: String,
        kind: ErrorKind,
        message: String,
    },
}

impl RefreshError {
    #[inline]
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        match *self {
            Self::Read { kind, .. } | Self::Spawn { kind, .. } => kind,
            Self::Restore { .. } => ErrorKind::Infra,
            Self::Exited { .. } | Self::OutsideRegistry { .. } | Self::Signaled { .. } => {
                ErrorKind::Failure
            }
        }
    }
}

#[must_use]
#[inline]
pub fn argv(head: &BazelHead) -> Vec<String> {
    mod_deps(head, "update")
}

fn mod_deps(head: &BazelHead, mode: &str) -> Vec<String> {
    let mut argv = head.argv("mod");
    argv.extend(["deps".to_owned(), format!("--lockfile_mode={mode}")]);
    argv
}

fn mod_tidy(head: &BazelHead, options: &[&str]) -> Vec<String> {
    let mut argv = head.argv("mod");
    argv.push("tidy".to_owned());
    argv.extend(options.iter().map(|option| (*option).to_owned()));
    argv
}

fn exit_code(runner: &dyn Runner, workspace: &Path, argv: &[String]) -> Result<i32, RefreshError> {
    let status = runner
        .run_without_stdout(argv, workspace, &[])
        .map_err(|error| RefreshError::Spawn {
            argv: argv.join(" "),
            kind: ErrorKind::of_io(&error),
            message: error.to_string(),
        })?;
    status.code.ok_or_else(|| RefreshError::Signaled {
        argv: argv.join(" "),
    })
}

fn exited(argv: &[String], code: i32) -> RefreshError {
    RefreshError::Exited {
        argv: argv.join(" "),
        code,
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, RefreshError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(RefreshError::Read {
            kind: ErrorKind::of_io(&error),
            message: error.to_string(),
            path: path.display().to_string(),
        }),
    }
}

#[inline]
pub fn require_workspace_registries(
    workspace: &Path,
    head: &BazelHead,
    verb: &str,
) -> Result<(), RefreshError> {
    if !rc::current().read_user_rc {
        return Ok(());
    }
    let env_get = |name: &str| env::var(name).ok();
    let git_ignores = |path: &Path| capture::git_ignores_in_workspace(workspace, path);
    rc::outside_registry(
        &env_get,
        workspace,
        &rc::read_file,
        &git_ignores,
        head,
        verb,
    )
    .map_or(Ok(()), |at| Err(RefreshError::OutsideRegistry { at }))
}

#[inline]
pub fn require_workspace_registries_to_build(
    workspace: &Path,
    head: &BazelHead,
    verb: &str,
) -> Result<(), RefreshError> {
    let env_get = |name: &str| env::var(name).ok();
    if !rc::current().read_user_rc {
        return Ok(());
    }
    if !workspace.join(ROOT_LOCK).exists()
        && !rc::creates_lock(&env_get, workspace, &rc::read_file, head, verb)
    {
        return Ok(());
    }
    require_workspace_registries(workspace, head, verb)?;
    require_workspace_registries(workspace, head, "mod")
}

#[inline]
pub fn refresh(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<RootLock, RefreshError> {
    let path = workspace.join(ROOT_LOCK);
    let Some(before) = read(&path)? else {
        return Ok(RootLock::Absent);
    };
    require_workspace_registries(workspace, head, "mod")?;
    let argv = argv(head);
    let code = exit_code(runner, workspace, &argv)?;
    if code != 0i32 {
        return Err(exited(&argv, code));
    }
    Ok(if read(&path)?.as_deref() == Some(before.as_slice()) {
        RootLock::Unchanged
    } else {
        RootLock::Rewritten
    })
}

#[inline]
pub fn check(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<Freshness, RefreshError> {
    freshness(runner, workspace, &mod_deps(head, "error"))
}

fn freshness(
    runner: &dyn Runner,
    workspace: &Path,
    argv: &[String],
) -> Result<Freshness, RefreshError> {
    if read(&workspace.join(ROOT_LOCK))?.is_none() {
        return Ok(Freshness::Absent);
    }
    match exit_code(runner, workspace, argv)? {
        0i32 => Ok(Freshness::Current),
        EXTERNAL_DEPS_EXIT => Ok(Freshness::Stale {
            code: EXTERNAL_DEPS_EXIT,
        }),
        code => Err(exited(argv, code)),
    }
}

fn module_files(workspace: &Path) -> Result<Vec<PathBuf>, RefreshError> {
    let root = workspace.join(ROOT_MODULE);
    let Some(bytes) = read(&root)? else {
        return Ok(Vec::new());
    };
    let text = String::from_utf8_lossy(&bytes);
    let read_include = |label: &str| {
        let rel = dx_module_bazel::label_path(label)?;
        let path = workspace.join(&rel);
        read(&path)
            .map_err(|error| error.to_string())?
            .map(|content| String::from_utf8_lossy(&content).into_owned())
            .ok_or_else(|| format!("{rel} does not exist"))
    };
    let files =
        dx_module_bazel::load_with_includes_labeled(&text, &read_include).map_err(|error| {
            RefreshError::Read {
                kind: ErrorKind::Failure,
                message: error.to_string(),
                path: root.display().to_string(),
            }
        })?;
    let mut paths = vec![root];
    for label in files.iter().filter_map(|entry| entry.0.as_deref()) {
        let rel = dx_module_bazel::label_path(label).map_err(|message| RefreshError::Read {
            kind: ErrorKind::Failure,
            message,
            path: label.to_owned(),
        })?;
        paths.push(workspace.join(rel));
    }
    Ok(paths)
}

#[inline]
pub fn tidy(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
    apply: bool,
) -> Result<Tidiness, RefreshError> {
    if read(&workspace.join(ROOT_MODULE))?.is_none() {
        return Ok(Tidiness::Absent);
    }
    if apply {
        tidy_apply(runner, workspace, head)
    } else {
        tidy_check(runner, workspace, head)
    }
}

fn tidy_check(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<Tidiness, RefreshError> {
    let argv = mod_tidy(head, &["--diff", "--lockfile_mode=error"]);
    match exit_code(runner, workspace, &argv)? {
        0i32 => Ok(Tidiness::Tidy),
        NEEDS_TIDY_EXIT => Ok(Tidiness::Untidy),
        EXTERNAL_DEPS_EXIT => Ok(Tidiness::Stale {
            code: EXTERNAL_DEPS_EXIT,
        }),
        code => Err(exited(&argv, code)),
    }
}

fn tidy_apply(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<Tidiness, RefreshError> {
    let mut before = Vec::new();
    for path in module_files(workspace)? {
        if let Some(bytes) = read(&path)? {
            before.push((path, bytes));
        }
    }
    require_workspace_registries(workspace, head, "mod")?;
    let argv = mod_tidy(head, &["--lockfile_mode=update"]);
    let _hold = StopHold::start();
    let ran = exit_code(runner, workspace, &argv);
    let mut changed = false;
    for entry in &before {
        let (path, bytes) = (&entry.0, &entry.1);
        if read(path)?.as_deref() == Some(bytes.as_slice()) {
            continue;
        }
        changed = true;
        if ran != Ok(0i32) {
            dx_atomic_fs::write_user_file(path, bytes).map_err(|error| RefreshError::Restore {
                message: error.to_string(),
                path: path.display().to_string(),
            })?;
        }
    }
    match ran? {
        0i32 if changed => Ok(Tidiness::Tidied),
        0i32 => Ok(Tidiness::Tidy),
        code => Err(exited(&argv, code)),
    }
}
