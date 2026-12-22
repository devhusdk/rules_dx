use crate::exec::umbrella::last_stderr_line;
use dx_adopt::module_lock;
use dx_adopt::module_lock::LockCheckError;
use dx_error::{DxError, ErrorKind};
use dx_path::host::Os;
use dx_path_resolve::lookup;
use dx_plan::args::Invocation;
use dx_plan::resolve::QueryRunner;
use dx_process::Runner;
use dx_process::root_lock::ROOT_LOCK;
use dx_process_core::{launcher_argv0, state_loss};
use dx_worktree::bazelisk;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn read_lock(workspace: &Path) -> Result<Option<Vec<u8>>, DxError> {
    match fs::read(workspace.join(ROOT_LOCK)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(DxError::new(
            ErrorKind::Infra,
            format!("cannot read {ROOT_LOCK}: {error}"),
        )),
    }
}

pub(super) fn refresh_lock(
    invocation: &Invocation,
    workspace: &Path,
    runner: &dyn Runner,
    bazel: &str,
    locked: bool,
) -> Result<(), DxError> {
    let mode = if locked { "update" } else { "off" };
    let mut argv = invocation.bazel_head().with_options(Vec::new()).argv("mod");
    if let Some(program) = argv.first_mut() {
        bazel.clone_into(program);
    }
    argv.extend(["deps".to_owned(), format!("--lockfile_mode={mode}")]);
    let (kind, detail) = match runner.run(&argv, workspace, &[]) {
        Ok(status) if status.code == Some(0i32) && !locked => return Ok(()),
        Ok(status) if status.code == Some(0i32) => {
            match module_lock::check_general_only(&workspace.join(ROOT_LOCK)) {
                Ok(()) => return Ok(()),
                Err(LockCheckError::Unreadable(message)) => (ErrorKind::Infra, message),
                Err(LockCheckError::Invalid(message)) => (ErrorKind::Failure, message),
            }
        }
        Ok(status) => (
            ErrorKind::Failure,
            match status.code {
                Some(code) => format!("exit {code}"),
                None => "killed by a signal".to_owned(),
            },
        ),
        Err(error) => (ErrorKind::Infra, error.to_string()),
    };
    Err(DxError::new(
        kind,
        format!("refreshing {ROOT_LOCK} failed ({detail})"),
    ))
}

pub(super) fn put_back(
    workspace: &Path,
    path: &str,
    old: &[u8],
    lock: Option<&[u8]>,
    error: &DxError,
) -> DxError {
    let failed: Vec<String> = [Some((path, old)), lock.map(|bytes| (ROOT_LOCK, bytes))]
        .into_iter()
        .flatten()
        .filter_map(|(rel, bytes)| {
            let blocked = dx_atomic_fs::write_atomic(&workspace.join(rel), bytes).err()?;
            Some(format!("restoring {rel} failed: {blocked}"))
        })
        .collect();
    let outcome = if failed.is_empty() {
        format!("{path} restored")
    } else {
        failed.join("; ")
    };
    DxError::new(error.kind(), format!("{}; {outcome}", error.message()))
}

pub(super) fn refresh_with_pinned_bazel(
    invocation: &Invocation,
    workspace: &Path,
    runner: &dyn Runner,
    query_runner: Option<&dyn QueryRunner>,
    wrote: &mut Vec<String>,
) -> Result<(), DxError> {
    let Some(before) = read_lock(workspace)? else {
        return Ok(());
    };
    let bazel = match bazelisk::pinned_version(workspace) {
        Some(version) => pinned_bazel(workspace, runner, query_runner, &version)?,
        None => launcher_argv0().to_owned(),
    };
    state_loss::expect_other_bazel();
    refresh_lock(invocation, workspace, runner, &bazel, true)
        .map_err(|error| put_back(workspace, ROOT_LOCK, &before, None, &error))?;
    if read_lock(workspace)?.as_deref() != Some(before.as_slice())
        && !wrote.iter().any(|rel| rel == ROOT_LOCK)
    {
        wrote.push(ROOT_LOCK.to_owned());
    }
    Ok(())
}

fn pinned_bazel(
    workspace: &Path,
    runner: &dyn Runner,
    query_runner: Option<&dyn QueryRunner>,
    pinned: &str,
) -> Result<String, DxError> {
    let (mut found, mut failed) = (None, None);
    for program in bazels(&runner.vars()) {
        match release(workspace, query_runner, &program) {
            Ok(version) if version == pinned => return Ok(program),
            Ok(version) => found = found.or(Some(version)),
            Err(error) => {
                failed =
                    failed.or_else(|| {
                        Some(error.with_context(format!(
                            "{ROOT_LOCK} not refreshed: `{program} --version`"
                        )))
                    });
            }
        }
    }
    Err(failed.unwrap_or_else(|| {
        DxError::failure(format!(
            "{ROOT_LOCK} not refreshed: the workspace pins Bazel {pinned}, but `bazel` is {}; put Bazelisk on PATH as `bazel`",
            found.unwrap_or_default()
        ))
    }))
}

fn release(
    workspace: &Path,
    query_runner: Option<&dyn QueryRunner>,
    program: &str,
) -> Result<String, DxError> {
    let query = query_runner.ok_or_else(|| DxError::infra("nothing can run it"))?;
    let argv = [program.to_owned(), "--version".to_owned()];
    let answer = query
        .run_info(&argv, workspace)
        .map_err(|error| DxError::infra(error.to_string()))?;
    String::from_utf8_lossy(&answer.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("bazel ")?.split_whitespace().next())
        .map(|version| version.trim_end_matches('-').to_owned())
        .ok_or_else(|| {
            DxError::failure(format!("no version ({})", last_stderr_line(&answer.stderr)))
        })
}

fn bazels(vars: &[(OsString, OsString)]) -> Vec<String> {
    let var = |name: &str| {
        vars.iter()
            .find(|entry| entry.0.eq_ignore_ascii_case(name))
            .map(|entry| entry.1.as_os_str())
            .filter(|value| !value.is_empty())
    };
    let path = var("PATH").unwrap_or_else(|| OsStr::new(""));
    let on_path = ["bazel", "bazelisk"]
        .into_iter()
        .flat_map(|command| lookup::commands_in(path, command, Os::host()));
    [Some(OsStr::new(launcher_argv0())), var("BAZELISK")]
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .chain(on_path)
        .map(|program| program.to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_plan::resolve::QueryResult;
    use std::io;

    struct Answers(&'static str);

    impl QueryRunner for Answers {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(QueryResult {
                code: Some(0),
                stdout: self.0.as_bytes().to_vec(),
                stderr: Vec::new(),
            })
        }
    }

    #[test]
    fn a_release_is_the_version_without_the_label_of_a_packager() {
        for (stdout, want) in [
            ("bazel 8.4.0\n", Some("8.4.0")),
            ("bazel 9.4.0-dx14\n", Some("9.4.0-dx14")),
            ("bazel 8.4.0 Homebrew\n", Some("8.4.0")),
            ("bazel 8.4.0- (@non-git)\n", Some("8.4.0")),
            ("wrapper\nbazel 8.4.0\n", Some("8.4.0")),
            ("bazel \n", None),
            ("", None),
        ] {
            let found = release(Path::new("/w"), Some(&Answers(stdout)), "bazel").ok();
            assert_eq!(found.as_deref(), want, "{stdout:?}");
        }
    }
}
