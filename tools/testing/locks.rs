//! Re-records `MODULE.bazel.lock`, the nested cache sets and the nested locks: `tools/dx run //tools/testing:locks`.
//! `-- --check [<fixture>...]` records the root lock from scratch, restores it, and fails when the
//! record differs or a named consumer fixture's lock is stale.
//! Bazel flags after a second `--` reach every Bazel command.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const RECORD: &str = "tools/dx run //tools/testing:locks";
const TESTLOGS: &str = "bazel-testlogs";
const LOCK: &str = "MODULE.bazel.lock";

#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// Runs Bazel with these arguments.
    Bazel(Vec<String>),
    /// Runs Bazel with these arguments without a root lock, then puts the old lock back; fails when
    /// the new one differs.
    Fresh(Vec<String>),
}

/// The steps of `args`, in order; the run stops at the first that fails.
fn steps(args: &[String]) -> Result<Vec<Step>, String> {
    let mut parts = args.splitn(2, |arg| arg == "--");
    let ours = parts.next().unwrap_or_default();
    let flags = parts.next().unwrap_or_default();
    let (check, names) = match ours.split_first() {
        Some((first, rest)) if first == "--check" => (true, rest),
        _ => (false, ours),
    };
    if let Some(arg) = names.iter().find(|arg| arg.starts_with('-')) {
        return Err(format!("unknown flag {arg}"));
    }
    if !check && !names.is_empty() {
        return Err("fixture names need --check; a record re-records every lock".to_owned());
    }
    let command = |head: &[&str], tail: &[&str]| -> Vec<String> {
        head.iter()
            .map(|arg| (*arg).to_owned())
            .chain(flags.iter().cloned())
            .chain(tail.iter().map(|arg| (*arg).to_owned()))
            .collect()
    };
    // After the forwarded flags, since `--config=ci` expands to `--lockfile_mode=error`.
    let root = command(
        &["mod", "deps", "--noshow_progress"],
        &["--lockfile_mode=update"],
    );
    if check {
        let mut plan = vec![Step::Fresh(root)];
        if !names.is_empty() {
            let mut tail = vec!["//tools/testing:consumer_locks", "--", "--check"];
            tail.extend(names.iter().map(String::as_str));
            plan.push(Step::Bazel(command(
                &["run", "--lockfile_mode=error"],
                &tail,
            )));
        }
        return Ok(plan);
    }
    Ok([
        root,
        command(&["test", "--config=nested_record"], &["//..."]),
        command(
            &["run"],
            &["//tools/testing:nested_cache_update", "--", TESTLOGS],
        ),
        command(
            &["run"],
            &[
                "//tools/testing:consumer_locks",
                "--",
                "--records",
                TESTLOGS,
            ],
        ),
        command(&["run"], &["//tools/testing:consumer_locks"]),
    ]
    .into_iter()
    .map(Step::Bazel)
    .collect())
}

#[expect(
    clippy::disallowed_methods,
    reason = "a record runs for hours and Bazel exits on its own"
)]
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

/// Runs `record` without the root lock and puts the old lock back; fails when the new one differs.
fn fresh(workspace: &Path, record: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
    let path = workspace.join(LOCK);
    let read = |path: &Path| {
        std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
    };
    let kept = read(&path)?;
    std::fs::remove_file(&path)
        .map_err(|error| format!("cannot remove {}: {error}", path.display()))?;
    let recorded = record().and_then(|()| read(&path));
    std::fs::write(&path, &kept)
        .map_err(|error| format!("cannot restore {}: {error}", path.display()))?;
    if recorded? == kept {
        Ok(())
    } else {
        Err(format!(
            "{LOCK} recorded from scratch on this host differs from the checked-in one"
        ))
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let plan = steps(args)?;
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or_else(|| format!("BUILD_WORKSPACE_DIRECTORY is not set; run me with `{RECORD}`"))?;
    for step in plan {
        match step {
            Step::Bazel(args) => bazel(&workspace, &args)?,
            Step::Fresh(args) => fresh(&workspace, &|| bazel(&workspace, &args))?,
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("locks: {error}");
            eprintln!("locks: re-record every lock with `{RECORD}` and commit them");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(args: &[&str]) -> Result<Vec<String>, String> {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let shown = |step: &Step| match step {
            Step::Bazel(args) => args.join(" "),
            Step::Fresh(args) => format!("fresh: {}", args.join(" ")),
        };
        steps(&args).map(|plan| plan.iter().map(shown).collect())
    }

    #[test]
    fn a_record_writes_the_root_lock_then_the_nested_sets_and_locks() {
        assert_eq!(
            plan(&["--", "--jobs=4"]).expect("record"),
            [
                "mod deps --noshow_progress --jobs=4 --lockfile_mode=update",
                "test --config=nested_record --jobs=4 //...",
                "run --jobs=4 //tools/testing:nested_cache_update -- bazel-testlogs",
                "run --jobs=4 //tools/testing:consumer_locks -- --records bazel-testlogs",
                "run --jobs=4 //tools/testing:consumer_locks",
            ]
        );
    }

    #[test]
    fn a_check_records_the_root_lock_from_scratch_and_checks_the_named_fixture_locks() {
        assert_eq!(
            plan(&["--check"]).expect("check"),
            ["fresh: mod deps --noshow_progress --lockfile_mode=update"]
        );
        assert_eq!(
            plan(&["--check", "harness", "--", "--config=ci"]).expect("check"),
            [
                "fresh: mod deps --noshow_progress --config=ci --lockfile_mode=update",
                "run --lockfile_mode=error --config=ci //tools/testing:consumer_locks -- --check harness",
            ]
        );
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::var_os("TEST_TMPDIR")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(name);
        std::fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    #[test]
    fn a_fresh_record_fails_on_other_bytes_and_restores_the_checked_in_lock() {
        let dir = scratch("fresh");
        let lock = dir.join(LOCK);
        let record = |text: &'static str| {
            let lock = lock.clone();
            move || {
                assert!(!lock.exists(), "the record starts without a lock");
                std::fs::write(&lock, text).map_err(|error| error.to_string())
            }
        };
        std::fs::write(&lock, "old").expect("lock");
        fresh(&dir, &record("old")).expect("same bytes");
        assert!(fresh(&dir, &record("new")).is_err());
        assert_eq!(std::fs::read_to_string(&lock).expect("lock"), "old");
        assert!(fresh(&dir, &|| Err("bazel failed".to_owned())).is_err());
        assert_eq!(std::fs::read_to_string(&lock).expect("lock"), "old");
    }

    #[test]
    fn rejects_unknown_flags_and_names_without_check() {
        assert!(plan(&["--bogus"]).is_err());
        assert!(plan(&["--check", "--bogus"]).is_err());
        assert!(plan(&["harness"]).is_err());
    }
}
