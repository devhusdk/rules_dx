//! Scratch directories and sandboxed git for tests.
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{self, Component, Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use dx_process_core::capture;
pub use tempfile::TempDir;

const GIT_DEADLINE: Duration = Duration::from_secs(120);
const PREFIX_KEEP: usize = 24;

/// A writer whose every call fails with the given error kind.
#[derive(Clone, Copy, Debug)]
pub struct FailingWriter(pub ErrorKind);

impl Write for FailingWriter {
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Err(self.0.into())
    }

    #[inline]
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(self.0.into())
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

fn bounded_prefix(prefix: &str) -> String {
    let sanitized: String = prefix
        .chars()
        .map(|char| {
            if char.is_ascii_alphanumeric() || char == '-' || char == '_' {
                char
            } else {
                '-'
            }
        })
        .collect();
    if sanitized.len() <= PREFIX_KEEP {
        return sanitized;
    }
    let kept: String = sanitized.chars().take(PREFIX_KEEP).collect();
    format!("{kept}-{:x}", fnv1a(prefix.as_bytes()))
}

fn scratch_base(lookup: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    lookup("TEST_TMPDIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(env::temp_dir, PathBuf::from)
}

/// Creates a unique scratch directory under `TEST_TMPDIR` or the system temp dir.
///
/// # Errors
///
/// Fails when the base directory cannot be created or resolved.
#[inline]
pub fn scratch(prefix: &str) -> Result<TempDir, String> {
    scratch_in(&scratch_base(|name| env::var_os(name)), prefix)
}

fn scratch_in(base: &Path, prefix: &str) -> Result<TempDir, String> {
    fs::create_dir_all(base)
        .map_err(|err| format!("test scratch creates {}: {err}", base.display()))?;
    let absolute = path::absolute(base)
        .map_err(|err| format!("test scratch resolves {}: {err}", base.display()))?;
    tempfile::Builder::new()
        .prefix(&bounded_prefix(prefix))
        .tempdir_in(&absolute)
        .map_err(|err| {
            format!(
                "test scratch creates {prefix:?} in {}: {err}",
                absolute.display()
            )
        })
}

/// Writes `text` to `rel` under `root`, creating parents.
///
/// # Errors
///
/// Fails when `rel` leaves `root` or the write fails.
#[inline]
pub fn write(root: &Path, rel: &str, text: &str) -> Result<(), String> {
    let stays_inside = Path::new(rel)
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if !stays_inside {
        return Err(format!(
            "test scratch refuses {rel:?}: it leaves {}",
            root.display()
        ));
    }
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("test scratch creates {}: {err}", parent.display()))?;
    }
    fs::write(&full, text).map_err(|err| format!("test scratch writes {}: {err}", full.display()))
}

/// Writes like [`write`], with an mtime an hour old, so a stamp of the file is not racy.
///
/// # Errors
///
/// Fails like [`write`], or when the mtime cannot be set.
#[inline]
pub fn write_settled(root: &Path, rel: &str, text: &str) -> Result<(), String> {
    write(root, rel, text)?;
    let full = root.join(rel);
    let past = SystemTime::now()
        .checked_sub(Duration::from_secs(3600))
        .ok_or("test scratch has no time an hour ago")?;
    fs::File::options()
        .write(true)
        .open(&full)
        .and_then(|file| file.set_modified(past))
        .map_err(|err| format!("test scratch ages {}: {err}", full.display()))
}

/// Points a git command at a sandbox so it ignores the ambient repository and config.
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

fn git_beside_bash(bash: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let bin = bash.parent().filter(|dir| dir.ends_with("usr/bin"))?;
    let git = bin.parent()?.parent()?.join("bin").join("git.exe");
    exists(&git).then_some(git)
}

/// The git program to run, the Git for Windows one beside bash on Windows.
#[must_use]
#[inline]
pub fn git_program() -> PathBuf {
    env::var_os("BAZEL_SH")
        .filter(|_| cfg!(windows))
        .and_then(|bash| git_beside_bash(Path::new(&bash), &|path| path.is_file()))
        .unwrap_or_else(|| PathBuf::from("git"))
}

/// Runs git in `root` under a sandbox and returns its trimmed stdout.
///
/// # Errors
///
/// Fails when git cannot run or exits non-zero.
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
    let output = capture::run_captured(&mut cmd, GIT_DEADLINE)
        .map_err(|err| format!("git {args:?} in {}: {err}", root.display()))?;
    if !output.success() {
        let stderr = output.stderr_text();
        let detail = if stderr.is_empty() {
            output.stdout_text().trim().to_owned()
        } else {
            stderr
        };
        let status = output.code.map_or_else(
            || "killed by a signal".to_owned(),
            |code| format!("exit {code}"),
        );
        return Err(format!("git {args:?} failed ({status}): {detail}"));
    }
    Ok(output.stdout_text().trim().to_owned())
}

/// Removes a directory link without touching its target.
///
/// # Errors
///
/// Fails when the link cannot be removed.
#[inline]
pub fn remove_directory_link(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let removed = fs::remove_dir(path);
    #[cfg(not(windows))]
    let removed = fs::remove_file(path);
    removed
}

/// Whether the process runs as the superuser.
#[must_use]
#[inline]
pub fn running_as_root() -> bool {
    #[cfg(unix)]
    let root = dx_os_sys::process::effective_user_id() == 0;
    #[cfg(not(unix))]
    let root = false;
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::fs::Permissions;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt as _;
    #[cfg(not(windows))]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_dir;

    fn git_in(repo: &Path) -> Command {
        let mut cmd = Command::new(git_program());
        let _repo: &mut Command = cmd.arg("-C").arg(repo);
        cmd
    }

    #[cfg(windows)]
    fn directory_link(target: &Path, link: &Path) -> io::Result<()> {
        symlink_dir(target, link)
    }

    #[cfg(not(windows))]
    fn directory_link(target: &Path, link: &Path) -> io::Result<()> {
        symlink(target, link)
    }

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
            git_beside_bash(Path::new("/git/usr/bin/bash.exe"), &exists).as_deref(),
            Some(git)
        );
        assert_eq!(
            git_beside_bash(Path::new("/msys64/usr/bin/bash.exe"), &exists),
            None
        );
        assert_eq!(
            git_beside_bash(Path::new("/git/bin/bash.exe"), &exists),
            None
        );
    }

    #[test]
    fn long_prefixes_stay_inside_the_windows_path_limit() {
        let long = "dx-exec-test-audit-live-exec__audit__audit_live__audit_live_license_names_uncovered_dependency_sets-license-__go_tests_fixtures_hello:hello-5-ws-";
        let bounded = bounded_prefix(long);
        assert!(bounded.len() <= PREFIX_KEEP + 1 + 16, "{}", bounded.len());
        assert!(bounded.starts_with("dx-exec-test-audit-l"), "{bounded}");
        assert_eq!(bounded, bounded_prefix(long), "stable");
        assert_ne!(bounded, bounded_prefix(&format!("{long}x")), "distinct");
        assert_eq!(
            bounded_prefix("dx-clean-walk-"),
            "dx-clean-walk-",
            "short prefixes pass through"
        );
        assert!(
            !bounded.contains(':'),
            "separators are sanitized: {bounded}"
        );
    }

    #[test]
    fn write_creates_nested_parents() {
        let dir = scratch("dx-test-scratch-write-").unwrap();
        write(dir.path(), "a/b/c.txt", "hello").unwrap();
        let text = fs::read_to_string(dir.path().join("a/b/c.txt")).expect("read back");
        assert_eq!(text, "hello");
    }

    #[test]
    fn write_overwrites_existing_file() {
        let dir = scratch("dx-test-scratch-write-").unwrap();
        write(dir.path(), "file.txt", "first").unwrap();
        write(dir.path(), "file.txt", "second").unwrap();
        let text = fs::read_to_string(dir.path().join("file.txt")).expect("read back");
        assert_eq!(text, "second");
    }

    #[test]
    fn scratch_uses_prefix_and_exists() {
        let dir = scratch("dx-test-scratch-").unwrap();
        assert!(dir.path().is_dir(), "scratch exists: {:?}", dir.path());
        let name = dir.path().file_name().expect("tempdir has a name");
        assert!(
            name.to_string_lossy().starts_with("dx-test-scratch-"),
            "prefix honored: {name:?}"
        );
    }

    #[test]
    fn scratch_base_prefers_test_tmpdir() {
        let set = scratch_base(|_| Some("/bazel/test_tmp".into()));
        assert_eq!(set, PathBuf::from("/bazel/test_tmp"));
        assert_eq!(scratch_base(|_| Some("".into())), env::temp_dir());
        assert_eq!(scratch_base(|_| None), env::temp_dir());
    }

    #[test]
    fn scratch_lives_under_test_tmpdir_under_bazel() {
        let Some(base) = env::var_os("TEST_TMPDIR").filter(|dir| !dir.is_empty()) else {
            return;
        };
        let dir = scratch("dx-test-scratch-base-").unwrap();
        assert!(
            dir.path().starts_with(&base),
            "{:?} under {base:?}",
            dir.path()
        );
    }

    #[test]
    fn scratches_are_unique() {
        let first = scratch("dx-test-scratch-").unwrap();
        let second = scratch("dx-test-scratch-").unwrap();
        assert_ne!(first.path(), second.path(), "unique dirs");
    }

    #[test]
    fn scratch_cleans_on_drop() {
        let path = {
            let dir = scratch("dx-test-scratch-").unwrap();
            let path = dir.path().to_path_buf();
            assert!(path.is_dir(), "exists before drop");
            path
        };
        assert!(!path.exists(), "removed on drop: {path:?}");
    }

    #[test]
    fn remove_directory_link_keeps_the_target() {
        let dir = scratch("dx-test-scratch-link-").unwrap();
        let target = dir.path().join("target");
        fs::create_dir_all(&target).expect("target");
        fs::write(target.join("marker"), "marker").expect("marker");
        let link = dir.path().join("link");
        directory_link(&target, &link).expect("directory link");
        remove_directory_link(&link).expect("remove directory link");
        assert!(fs::symlink_metadata(&link).is_err(), "link removed");
        assert_eq!(
            fs::read_to_string(target.join("marker")).expect("marker survives"),
            "marker",
            "the target is not followed"
        );
    }

    #[test]
    fn isolate_git_ignores_ambient_repos_and_config() {
        let dir = scratch("dx-isolate-git-").unwrap();
        let sandbox = dir.path().canonicalize().expect("canonical");
        let repo = sandbox.join("repo");
        fs::create_dir_all(&repo).expect("repo dir");
        let mut probe = git_in(&repo);
        let _probe_args: &mut Command = probe.args(["rev-parse", "--is-inside-work-tree"]);
        let _probe_sandbox = isolate_git(&mut probe, &sandbox);
        assert!(!probe.output().expect("git").status.success(), "not a repo");
        let mut init = git_in(&repo);
        let _init_args: &mut Command = init.args(["init", "-q"]);
        let _init_sandbox = isolate_git(&mut init, &sandbox);
        assert!(init.status().expect("git").success());
        let mut list = git_in(&repo);
        let _list_args: &mut Command = list.args(["config", "--global", "--list"]);
        let _list_sandbox = isolate_git(&mut list, &sandbox);
        let out = list.output().expect("git");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "");
    }

    #[cfg(unix)]
    #[test]
    fn running_as_root_matches_reading_a_mode_000_file() {
        let dir = scratch("dx-test-scratch-root-").unwrap();
        let locked = dir.path().join("locked");
        fs::write(&locked, "x").unwrap();
        fs::set_permissions(&locked, Permissions::from_mode(0o000u32)).unwrap();
        assert_eq!(running_as_root(), fs::read(&locked).is_ok());
    }

    #[test]
    fn write_refuses_paths_that_leave_the_root() {
        let dir = scratch("dx-test-scratch-escape-").unwrap();
        let root = dir.path().join("root");
        fs::create_dir_all(&root).unwrap();
        let outside = dir.path().join("outside.txt");
        let absolute = outside.to_string_lossy().into_owned();
        for rel in [
            absolute.as_str(),
            "../outside.txt",
            "a/../../outside.txt",
            "C:\\x\\y",
        ] {
            let result = write(&root, rel, "x");
            if cfg!(windows) || rel != "C:\\x\\y" {
                assert!(result.is_err(), "{rel} must be refused");
            }
        }
        assert!(!outside.exists(), "nothing written outside the root");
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

    #[test]
    fn isolate_git_drops_identity_and_date_overrides() {
        let sandbox = scratch("git-identity").unwrap();
        let root = sandbox.path().join("repo");
        fs::create_dir_all(&root).unwrap();
        let _init = git(&root, sandbox.path(), &["init", "-q"]).unwrap();
        let mut commit = git_in(&root);
        let _commit_args: &mut Command = commit.args([
            "-c",
            "user.name=dx",
            "-c",
            "user.email=dx@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
        ]);
        for var in [
            "GIT_AUTHOR_NAME",
            "GIT_AUTHOR_EMAIL",
            "GIT_COMMITTER_NAME",
            "GIT_COMMITTER_EMAIL",
        ] {
            let _ambient: &mut Command = commit.env(var, "ambient");
        }
        let _commit_sandbox = isolate_git(&mut commit, sandbox.path());
        assert!(commit.status().unwrap().success());
        assert_eq!(
            git(
                &root,
                sandbox.path(),
                &["log", "-1", "--format=%an <%ae> %cn <%ce>"]
            )
            .unwrap(),
            "dx <dx@example.com> dx <dx@example.com>"
        );
    }

    #[test]
    fn scratch_creates_a_missing_base_and_returns_absolute_paths() {
        let dir = scratch("dx-test-scratch-base-").unwrap();
        let missing = dir.path().join("not/yet");
        let made = scratch_in(&missing, "dx-x-").unwrap();
        assert!(made.path().is_dir());
        assert!(made.path().is_absolute());
        let relative = scratch_in(Path::new("."), "dx-rel-").unwrap();
        assert!(relative.path().is_absolute(), "{:?}", relative.path());
    }
}
