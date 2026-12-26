use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::{
    Env, check_stdout_write, emit_built, emit_event, emit_started, operational,
};
use dx_output::OutputMode;
use dx_output::{FinishedCounts, NoticeEvent, command_finished, notice_event};
use dx_plan::args::Invocation;
use dx_process::BazelHead;
use dx_process::root_lock;
use dx_process::root_lock::{Freshness, ROOT_LOCK, RootLock};

enum Outcome {
    Done(NoticeCode, String),
    Failed(String),
    Missing,
    Stale(i32),
}

#[must_use]
#[inline]
pub fn execute_lock(invocation: &Invocation, env: Env<'_>) -> i32 {
    let Env {
        workspace,
        runner,
        out,
        err,
        query_runner: _query_runner,
        temp_dir: _temp_dir,
        tree: _tree,
        pid: _pid,
        nonce: _nonce,
        ci: _ci,
        audit_today: _audit_today,
        actions: _actions,
        proc_root: _proc_root,
        edit_commit_json: _edit_commit_json,
    } = env;
    let json = invocation.output == OutputMode::Json;
    if json && let Err(exit) = emit_started(invocation, out) {
        return exit;
    }
    let head = BazelHead::default().with_startup(invocation.bazel_head().startup);
    let outcome = if invocation.applies() {
        match root_lock::refresh(runner, workspace, &head) {
            Ok(RootLock::Rewritten) => {
                Outcome::Done(NoticeCode::LockUpdated, format!("updated {ROOT_LOCK}"))
            }
            Ok(RootLock::Unchanged) => {
                Outcome::Done(NoticeCode::LockCurrent, format!("{ROOT_LOCK} is current"))
            }
            Ok(RootLock::Absent) => Outcome::Missing,
            Ok(_) => Outcome::Failed(format!("{ROOT_LOCK} not updated: unknown result")),
            Err(error) => Outcome::Failed(format!("{ROOT_LOCK} not updated: {error}")),
        }
    } else {
        match root_lock::check(runner, workspace, &head) {
            Ok(Freshness::Current) => {
                Outcome::Done(NoticeCode::LockCurrent, format!("{ROOT_LOCK} is current"))
            }
            Ok(Freshness::Absent) => Outcome::Missing,
            Ok(Freshness::Stale { code }) => Outcome::Stale(code),
            Ok(_) => Outcome::Failed(format!("{ROOT_LOCK} not checked: unknown freshness")),
            Err(error) => Outcome::Failed(format!("{ROOT_LOCK} not checked: {error}")),
        }
    };
    match outcome {
        Outcome::Done(code, message) => {
            if json {
                let notice = NoticeEvent {
                    related_command: Some("lock".to_owned()),
                    path: Some(ROOT_LOCK.to_owned()),
                    ..NoticeEvent::info(code, message)
                };
                if let Err(exit) = emit_built(out, notice_event(&notice)) {
                    return exit;
                }
                return match emit_event(out, &command_finished(0, &FinishedCounts::default())) {
                    Ok(()) => 0,
                    Err(exit) => exit,
                };
            }
            if invocation.chatty()
                && let Err(exit) = check_stdout_write(writeln!(out, "dx lock: {message}"))
            {
                return exit;
            }
            0
        }
        Outcome::Missing => operational(
            invocation,
            out,
            err,
            ErrorCode::LockMissing,
            &format!("{ROOT_LOCK} does not exist"),
        ),
        Outcome::Stale(code) => operational(
            invocation,
            out,
            err,
            ErrorCode::LockStale,
            &format!(
                "{ROOT_LOCK} is stale: bazel mod deps --lockfile_mode=error exited {code}; run dx lock --apply"
            ),
        ),
        Outcome::Failed(message) => {
            operational(invocation, out, err, ErrorCode::LockFailed, &message)
        }
    }
}

#[cfg(test)]
mod tests {
    use dx_cli_testing::{Cli, event_codes, json_events};
    use dx_exec_core::common::Env;
    use dx_plan::args::Invocation;
    use std::fs;

    #[derive(Debug)]
    enum Lock {}

    impl Cli for Lock {
        fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
            super::execute_lock(invocation, env)
        }
    }

    type Harness = dx_cli_testing::Harness<Lock>;

    fn lock_workspace(name: &str, recorded: &str) -> Harness {
        let mut harness = Harness::new(name);
        harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
        harness.write_source("MODULE.bazel.lock", "kept\n");
        harness.recorded_lock = Some(recorded.as_bytes().to_vec());
        harness
    }

    fn module_argvs(harness: &Harness) -> Vec<Vec<String>> {
        harness
            .build_argv
            .borrow()
            .iter()
            .filter(|argv| argv.iter().any(|arg| arg == "mod"))
            .cloned()
            .collect()
    }

    fn lock_text(harness: &Harness) -> String {
        fs::read_to_string(harness.workspace.join("MODULE.bazel.lock")).expect("lock")
    }

    fn runs_in(argvs: &[Vec<String>], mode: &str) -> bool {
        argvs.iter().any(|argv| {
            argv.iter()
                .any(|arg| arg == &format!("--lockfile_mode={mode}"))
        })
    }

    #[test]
    fn check_reports_each_state_in_json_and_never_writes() {
        for (recorded, want_exit, want_code) in [
            ("kept\n", 0i32, "lock_current"),
            ("fresh\n", 1i32, "lock_stale"),
        ] {
            let harness = lock_workspace(&format!("lock-check-{want_code}"), recorded);
            let (code, out, err) = harness.run(&["lock", "--output=json"]);
            assert_eq!(code, want_exit, "{out}{err}");
            assert_eq!(event_codes(&json_events(&out)), [want_code], "{out}");
            assert_eq!(lock_text(&harness), "kept\n");
            let argvs = module_argvs(&harness);
            assert!(runs_in(&argvs, "error"), "{argvs:?}");
            assert!(!runs_in(&argvs, "update"), "{argvs:?}");
        }
    }

    #[test]
    fn check_names_a_stale_lock_in_text() {
        let harness = lock_workspace("lock-check-text", "fresh\n");
        let (code, out, err) = harness.run(&["lock"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(err.contains("lock_stale"), "{err}");
        assert!(err.contains("run dx lock --apply"), "{err}");
        assert_eq!(lock_text(&harness), "kept\n");
    }

    #[test]
    fn check_reports_a_bazel_that_cannot_start_as_lock_failed() {
        let mut harness = lock_workspace("lock-check-launch", "kept\n");
        harness.io_error = true;
        let (code, out, err) = harness.run(&["lock", "--output=json"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert_eq!(event_codes(&json_events(&out)), ["lock_failed"], "{out}");
        assert_eq!(lock_text(&harness), "kept\n");
    }

    #[test]
    fn apply_rewrites_a_stale_lock_and_leaves_a_current_one() {
        for (recorded, want_code) in [("fresh\n", "lock_updated"), ("kept\n", "lock_current")] {
            let harness = lock_workspace(&format!("lock-update-{want_code}"), recorded);
            let (code, out, err) = harness.run(&["lock", "--apply", "--output=json"]);
            assert_eq!(code, 0i32, "{out}{err}");
            assert_eq!(event_codes(&json_events(&out)), [want_code], "{out}");
            assert_eq!(lock_text(&harness), recorded);
            let argvs = module_argvs(&harness);
            assert!(runs_in(&argvs, "update"), "{argvs:?}");
            assert!(!runs_in(&argvs, "error"), "{argvs:?}");
        }
    }

    #[test]
    fn a_missing_lock_fails_both_modes_without_running_bazel() {
        for words in [&["lock"][..], &["lock", "--apply"][..]] {
            let harness = Harness::new("lock-missing");
            harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
            let (code, out, err) = harness.run(words);
            assert_eq!(code, 1i32, "{words:?}: {out}{err}");
            assert!(err.contains("lock_missing"), "{err}");
            assert!(module_argvs(&harness).is_empty(), "no module command runs");
        }
    }
}
