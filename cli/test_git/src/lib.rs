use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_path::host::{Os, host_filename_for};
use dx_process_core::capture;

const GIT_DEADLINE: Duration = Duration::from_secs(120);

#[inline]
pub fn isolate_git<'cmd>(cmd: &'cmd mut Command, sandbox: &Path) -> &'cmd mut Command {
    let home = sandbox.join(".home");
    let _env: &mut Command = cmd
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("GIT_CEILING_DIRECTORIES", sandbox);
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_AUTHOR_DATE",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "GIT_COMMITTER_DATE",
        "GIT_NAMESPACE",
    ] {
        let _removed: &mut Command = cmd.env_remove(var);
    }
    cmd
}

fn git_beside_bash(bash: &Path, os: Os, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let bin = bash.parent().filter(|dir| dir.ends_with("usr/bin"))?;
    let git = bin
        .parent()?
        .parent()?
        .join("bin")
        .join(host_filename_for("git", os));
    exists(&git).then_some(git)
}

#[must_use]
#[inline]
pub fn git_program() -> PathBuf {
    git_program_for(Os::host(), env::var_os("BAZEL_SH"), &|path| path.is_file())
}

fn git_program_for(os: Os, bazel_sh: Option<OsString>, exists: &dyn Fn(&Path) -> bool) -> PathBuf {
    bazel_sh
        .filter(|_| os == Os::Windows)
        .and_then(|bash| git_beside_bash(Path::new(&bash), os, exists))
        .unwrap_or_else(|| PathBuf::from("git"))
}

#[inline]
pub fn git(root: &Path, sandbox: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(git_program());
    let _root: &mut Command = cmd.arg("-C").arg(root);
    let _isolated = isolate_git(&mut cmd, sandbox);
    let _args: &mut Command = cmd
        .args([
            "-c",
            "user.name=dx",
            "-c",
            "user.email=dx@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args);
    match capture::run_git_command(&mut cmd, GIT_DEADLINE) {
        Ok(stdout) => Ok(String::from_utf8_lossy(&stdout).trim().to_owned()),
        Err(capture::GitError::Exit {
            code,
            stderr,
            stdout,
        }) => {
            let stderr = String::from_utf8_lossy(&stderr).trim().to_owned();
            let detail = if stderr.is_empty() {
                String::from_utf8_lossy(&stdout).trim().to_owned()
            } else {
                stderr
            };
            let status = code.map_or_else(
                || "killed by a signal".to_owned(),
                |code| format!("exit {code}"),
            );
            Err(format!("git {args:?} failed ({status}): {detail}"))
        }
        Err(error) => Err(format!("git {args:?} in {}: {error}", root.display())),
    }
}

/// Runs `git` like [`git`] and returns its trimmed stdout, panicking with the error on failure.
#[inline]
#[must_use]
pub fn git_ok(root: &Path, sandbox: &Path, args: &[&str]) -> String {
    match git(root, sandbox, args) {
        Ok(stdout) => stdout,
        Err(error) => panic!("{error}"),
    }
}

/// Runs `git init --quiet --initial-branch=main` in `root`, panicking on failure.
#[inline]
pub fn init_main(root: &Path, sandbox: &Path) {
    init_branch(root, sandbox, "main");
}

/// Runs `git init --quiet --bare --initial-branch=main <path>`, panicking on failure.
#[inline]
pub fn init_bare(path: &Path, sandbox: &Path) {
    let path = path.to_string_lossy();
    drop(git_ok(
        sandbox,
        sandbox,
        &["init", "--quiet", "--bare", "--initial-branch=main", &path],
    ));
}

/// Runs `git init --quiet --initial-branch=<branch>` in `root`, panicking on failure.
#[inline]
pub fn init_branch(root: &Path, sandbox: &Path, branch: &str) {
    let initial = format!("--initial-branch={branch}");
    drop(git(root, sandbox, &["init", "--quiet", &initial]).unwrap_or_else(|err| panic!("{err}")));
}

/// Stages everything in `root` and commits it with `message`, panicking on failure.
#[inline]
pub fn commit_all(root: &Path, sandbox: &Path, message: &str) {
    drop(git(root, sandbox, &["add", "."]).unwrap_or_else(|err| panic!("{err}")));
    drop(
        git(root, sandbox, &["commit", "--quiet", "-m", message])
            .unwrap_or_else(|err| panic!("{err}")),
    );
}

/// Tags `HEAD` in `root` with `name`, panicking on failure.
#[inline]
pub fn tag(root: &Path, sandbox: &Path, name: &str) {
    drop(git(root, sandbox, &["tag", name]).unwrap_or_else(|err| panic!("{err}")));
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::scratch;
    use std::fs;

    #[test]
    fn git_reads_only_sandbox_config() {
        let sandbox = scratch("git-helper").unwrap();
        let root = sandbox.path().join("repo");
        fs::create_dir_all(&root).expect("dir");
        let _init = git(&root, sandbox.path(), &["init", "-q"]).unwrap();
        assert!(root.join(".git").is_dir());
        let _commit = git(
            &root,
            sandbox.path(),
            &["commit", "-q", "--allow-empty", "-m", "x"],
        )
        .unwrap();
        assert_eq!(
            git(&root, sandbox.path(), &["log", "-1", "--format=%an <%ae>"]).unwrap(),
            "dx <dx@example.com>"
        );
        let origins = git(
            &root,
            sandbox.path(),
            &["config", "--list", "--show-origin"],
        )
        .unwrap();
        let sandbox_text = sandbox.path().to_string_lossy().into_owned();
        for line in origins.lines() {
            assert!(
                line.starts_with("command line:")
                    || line.starts_with("file:.git/")
                    || line.contains(&sandbox_text),
                "config outside the sandbox: {line}"
            );
        }
    }

    #[test]
    fn git_beside_bash_is_the_git_for_windows_bin_git() {
        let git = Path::new("/git/bin/git.exe");
        let exists = |path: &Path| path == git;
        assert_eq!(
            git_beside_bash(Path::new("/git/usr/bin/bash.exe"), Os::Windows, &exists).as_deref(),
            Some(git)
        );
        assert_eq!(
            git_beside_bash(Path::new("/msys64/usr/bin/bash.exe"), Os::Windows, &exists),
            None
        );
        assert_eq!(
            git_beside_bash(Path::new("/git/bin/bash.exe"), Os::Windows, &exists),
            None
        );
    }

    #[test]
    fn git_program_follows_the_os() {
        let exists = |path: &Path| path == Path::new("/git/bin/git.exe");
        let bash = || Some(OsString::from("/git/usr/bin/bash.exe"));
        assert_eq!(
            git_program_for(Os::Windows, bash(), &exists),
            Path::new("/git/bin/git.exe")
        );
        assert_eq!(
            git_program_for(Os::Windows, None, &exists),
            Path::new("git")
        );
        assert_eq!(
            git_program_for(Os::Linux, bash(), &exists),
            Path::new("git")
        );
    }

    #[test]
    fn git_error_names_stdout_when_stderr_is_empty() {
        let sandbox = scratch("git-empty-stderr").unwrap();
        let root = sandbox.path().join("repo");
        fs::create_dir_all(&root).unwrap();
        let _init = git(&root, sandbox.path(), &["init", "-q"]).unwrap();
        let _commit = git(
            &root,
            sandbox.path(),
            &["commit", "-q", "--allow-empty", "-m", "x"],
        )
        .unwrap();
        let err = git(&root, sandbox.path(), &["commit", "-m", "again"]).unwrap_err();
        assert!(err.contains("nothing to commit"), "{err}");
        assert!(err.contains("exit"), "{err}");
    }
}
