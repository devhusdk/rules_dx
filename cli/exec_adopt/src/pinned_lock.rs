use dx_adopt::module_lock;
use dx_adopt::module_lock::LockCheckError;
use dx_atomic_fs::path_io::read_if_exists;
use dx_error::{DxError, ErrorKind, Location};
use dx_exec_core::common::last_stderr_line;
use dx_path::host::Os;
use dx_path_resolve::lookup;
use dx_plan::args::Invocation;
use dx_plan::resolve::QueryRunner;
use dx_process::Runner;
use dx_process::root_lock::{ROOT_LOCK, require_workspace_registries};
use dx_process_core::{launcher_argv0, state_loss, with_program};
use dx_worktree::bazelisk;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

const VERSION_ENV: &str = "USE_BAZEL_VERSION";

pub(super) fn read_lock(workspace: &Path) -> Result<Option<Vec<u8>>, DxError> {
    read_if_exists(&workspace.join(ROOT_LOCK)).map_err(|error| {
        DxError::infra(error.to_string()).with_location(Some(Location::new(ROOT_LOCK)))
    })
}

pub(super) fn refresh_lock(
    invocation: &Invocation,
    workspace: &Path,
    runner: &dyn Runner,
    bazel: &str,
    locked: bool,
) -> Result<(), DxError> {
    let place = || Some(Location::new(ROOT_LOCK));
    let head = invocation.bazel_head().with_options(Vec::new());
    if locked {
        require_workspace_registries(workspace, &head, "mod").map_err(|error| {
            DxError::new(error.kind(), format!("{ROOT_LOCK} not refreshed: {error}"))
        })?;
    }
    let mode = if locked { "update" } else { "off" };
    let mut argv = with_program(bazel, head.argv("mod"));
    argv.extend(["deps".to_owned(), format!("--lockfile_mode={mode}")]);
    let (kind, detail, place) = match runner.run_quietly(&argv, workspace, &[]) {
        Ok(status) if status.code == Some(0i32) && !locked => return Ok(()),
        Ok(status) if status.code == Some(0i32) => {
            match module_lock::check_general_only(&workspace.join(ROOT_LOCK)) {
                Ok(()) => return Ok(()),
                Err(LockCheckError::Unreadable(message)) => (ErrorKind::Infra, message, place()),
                Err(LockCheckError::Invalid(message)) => (ErrorKind::Failure, message, place()),
            }
        }
        Ok(status) => (
            ErrorKind::Failure,
            match status.code {
                Some(code) => format!("exit {code}"),
                None => "killed by a signal".to_owned(),
            },
            None,
        ),
        Err(error) => (ErrorKind::Infra, error.to_string(), None),
    };
    Err(
        DxError::new(kind, format!("refreshing {ROOT_LOCK} failed ({detail})"))
            .with_location(place),
    )
}

pub(super) fn put_back(
    workspace: &Path,
    path: &str,
    old: &[u8],
    lock: Option<&[u8]>,
    error: &DxError,
) -> DxError {
    restore(workspace, path, old, lock, error).0
}

pub(super) fn restore<'path>(
    workspace: &Path,
    path: &'path str,
    old: &[u8],
    lock: Option<&[u8]>,
    error: &DxError,
) -> (DxError, Vec<&'path str>) {
    let (left, failed): (Vec<&str>, Vec<String>) =
        [Some((path, old)), lock.map(|bytes| (ROOT_LOCK, bytes))]
            .into_iter()
            .flatten()
            .filter_map(|(rel, bytes)| {
                let blocked = dx_atomic_fs::follow_link(workspace.join(rel))
                    .and_then(|file| dx_atomic_fs::write_user_file(&file, bytes))
                    .err()?;
                Some((rel, format!("restoring {rel} failed: {blocked}")))
            })
            .unzip();
    let outcome = if failed.is_empty() {
        format!("{path} restored")
    } else {
        failed.join("; ")
    };
    let error = error.reworded(format!("{}; {outcome}", error.message()));
    (error, left)
}

pub(super) fn refresh_with_pinned_bazel(
    invocation: &Invocation,
    workspace: &Path,
    runner: &dyn Runner,
    query_runner: &dyn QueryRunner,
    wrote: &mut Vec<String>,
) -> Result<String, DxError> {
    let bazel = pinned_bazel(workspace, runner, query_runner)
        .map_err(|error| error.with_context(format!("{ROOT_LOCK} not refreshed")))?;
    let Some(before) = read_lock(workspace)? else {
        return Ok(bazel);
    };
    refresh_lock(invocation, workspace, runner, &bazel, true)
        .map_err(|error| put_back(workspace, ROOT_LOCK, &before, None, &error))?;
    if read_lock(workspace)?.as_deref() != Some(before.as_slice())
        && !wrote.iter().any(|rel| rel == ROOT_LOCK)
    {
        wrote.push(ROOT_LOCK.to_owned());
    }
    Ok(bazel)
}

pub(super) fn pinned_bazel(
    workspace: &Path,
    runner: &dyn Runner,
    query_runner: &dyn QueryRunner,
) -> Result<String, DxError> {
    state_loss::expect_other_bazel();
    let locked = read_lock(workspace)?.is_some();
    let pin = match bazelisk::release_pin(workspace) {
        Some(pin) if locked => pin,
        _ => return Ok(launcher_argv0().to_owned()),
    };
    let vars = runner.vars();
    let unset = if var(&vars, VERSION_ENV).is_some() {
        format!("unset {VERSION_ENV} and ")
    } else {
        String::new()
    };
    let mut problems = Vec::new();
    for program in bazels(&vars) {
        problems.push(match release(workspace, query_runner, &program) {
            Ok(version) if pin.accepts(&version) => return Ok(program),
            Ok(version) => DxError::failure(format!(
                "the workspace pins Bazel {pin}, but `{program}` is {version}; {unset}put Bazelisk on PATH as `bazel`"
            )),
            Err(error) => error.with_context(format!("`{program} --version`")),
        });
    }
    Err(problems
        .into_iter()
        .min_by_key(|problem| problem.kind() == ErrorKind::Infra)
        .unwrap_or_else(|| DxError::infra("no `bazel` to run")))
}

fn release(
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    program: &str,
) -> Result<String, DxError> {
    let argv = [program.to_owned(), "--version".to_owned()];
    let answer = query_runner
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

fn var<'vars>(vars: &'vars [(OsString, OsString)], name: &str) -> Option<&'vars OsStr> {
    vars.iter()
        .find(|entry| entry.0.eq_ignore_ascii_case(name))
        .map(|entry| entry.1.as_os_str())
        .filter(|value| !value.is_empty())
}

fn bazels(vars: &[(OsString, OsString)]) -> Vec<String> {
    let path = var(vars, "PATH").unwrap_or_else(|| OsStr::new(""));
    let on_path = ["bazel", "bazelisk"]
        .into_iter()
        .flat_map(|command| lookup::commands_in(path, command, Os::host()));
    [Some(OsStr::new(launcher_argv0())), var(vars, "BAZELISK")]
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

    #[cfg(unix)]
    #[test]
    fn a_restore_writes_through_a_symlink() {
        let dir = dx_test_scratch::tempdir("dx-pinned-linked-");
        let root = dir.path();
        std::fs::write(root.join("shared"), "new").expect("shared");
        std::os::unix::fs::symlink("shared", root.join("MODULE.bazel")).expect("link");
        drop(put_back(
            root,
            "MODULE.bazel",
            b"old",
            None,
            &DxError::failure("no"),
        ));
        let link = std::fs::symlink_metadata(root.join("MODULE.bazel")).expect("meta");
        assert!(link.is_symlink());
        assert_eq!(std::fs::read(root.join("shared")).expect("shared"), b"old");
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
            let found = release(Path::new("/w"), &Answers(stdout), "bazel").ok();
            assert_eq!(found.as_deref(), want, "{stdout:?}");
        }
    }
}
