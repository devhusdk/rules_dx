use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const REFRESH: &str = "dx check --apply";
const LOCK: &str = "MODULE.bazel.lock";

fn check_command(args: &[String]) -> Result<Vec<String>, String> {
    let mut parts = args.splitn(2, |arg| arg == "--");
    let ours = parts.next().unwrap_or_default();
    let flags = parts.next().unwrap_or_default();
    if ours != ["--check"] {
        return Err("usage: locks --check [-- <bazel flags>]".to_owned());
    }
    Ok(["mod", "deps", "--noshow_progress"]
        .into_iter()
        .map(str::to_owned)
        .chain(flags.iter().cloned())
        .chain(["--lockfile_mode=update".to_owned()])
        .collect())
}

#[expect(clippy::disallowed_methods, reason = "Bazel exits on its own")]
fn bazel(workspace: &Path, args: &[String]) -> Result<(), String> {
    let status = Command::new("bazel")
        .args(args)
        .current_dir(workspace)
        .status()
        .map_err(|error| format!("cannot run bazel: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`bazel {}` failed", args.join(" ")))
    }
}

fn fresh(workspace: &Path, record: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
    let path = workspace.join(LOCK);
    let read = |file: &Path| {
        fs::read(file).map_err(|error| format!("cannot read {}: {error}", file.display()))
    };
    let kept = read(&path)?;
    fs::remove_file(&path).map_err(|error| format!("cannot remove {}: {error}", path.display()))?;
    let recorded = record().and_then(|()| read(&path));
    fs::write(&path, &kept)
        .map_err(|error| format!("cannot restore {}: {error}", path.display()))?;
    if recorded? == kept {
        Ok(())
    } else {
        Err(format!(
            "{LOCK} recorded from scratch on this host differs from the checked-in one; refresh it with `{REFRESH}` and commit it"
        ))
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let command = check_command(args)?;
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or("BUILD_WORKSPACE_DIRECTORY is not set; run me with `bazel run`")?;
    fresh(&workspace, &|| bazel(&workspace, &command))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            drop(writeln!(io::stderr(), "locks: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;

    fn command(args: &[&str]) -> Result<Vec<String>, String> {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        check_command(&owned)
    }

    #[test]
    fn a_check_records_the_root_lock_in_update_mode_with_the_given_flags() {
        let argv = command(&["--check", "--", "--config=ci"]).expect("check");
        assert_eq!(argv.first().map(String::as_str), Some("mod"));
        assert!(argv.contains(&"--config=ci".to_owned()));
        assert_eq!(
            argv.last().map(String::as_str),
            Some("--lockfile_mode=update")
        );
    }

    #[test]
    fn anything_but_a_check_is_refused() {
        for args in [&[][..], &["--bogus"], &["--check", "apple"], &["apple"]] {
            assert!(command(args).is_err(), "{args:?}");
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = env::var_os("TEST_TMPDIR")
            .map_or_else(env::temp_dir, PathBuf::from)
            .join(name);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    #[test]
    fn a_fresh_record_fails_on_other_bytes_and_restores_the_checked_in_lock() {
        let dir = scratch("fresh");
        let lock = dir.join(LOCK);
        let record = |text: &'static str| {
            let lock_path = lock.clone();
            move || {
                assert!(!lock_path.exists(), "the record starts without a lock");
                fs::write(&lock_path, text).map_err(|error| error.to_string())
            }
        };
        fs::write(&lock, "old").expect("lock");
        fresh(&dir, &record("old")).expect("same bytes");
        let differs = fresh(&dir, &record("new")).expect_err("other bytes");
        assert!(differs.contains(REFRESH), "{differs}");
        assert_eq!(fs::read_to_string(&lock).expect("lock"), "old");
        let failed = fresh(&dir, &|| Err("bazel failed".to_owned())).expect_err("bazel failed");
        assert_eq!(failed, "bazel failed");
        assert_eq!(fs::read_to_string(&lock).expect("lock"), "old");
    }
}
