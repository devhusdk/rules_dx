use dx_exec_core::common::{
    CODE_LOCK_CURRENT, CODE_LOCK_FAILED, CODE_LOCK_MISSING, CODE_LOCK_STALE, CODE_LOCK_UPDATED,
    Env, check_stdout_write, emit_built, emit_event, emit_started, operational,
};
use dx_output::{FinishedCounts, NoticeEvent, command_finished, notice_event};
use dx_plan::args::Invocation;
use dx_process::root_lock::{Freshness, ROOT_LOCK, RootLock};

enum Outcome {
    Done(&'static str, String),
    Missing,
    Stale(i32),
    Failed(String),
}

pub(crate) fn execute_lock(invocation: &Invocation, env: Env<'_>) -> i32 {
    let Env {
        workspace,
        runner,
        out,
        err,
        ..
    } = env;
    let json = invocation.output == dx_output::OutputMode::Json;
    if json && let Err(exit) = emit_started(invocation, out) {
        return exit;
    }
    let head = dx_process::BazelHead {
        startup: invocation.bazel_head().startup,
        ..dx_process::BazelHead::default()
    };
    let outcome = if invocation.check {
        match dx_process::root_lock::check(runner, workspace, &head) {
            Ok(Freshness::Current) => {
                Outcome::Done(CODE_LOCK_CURRENT, format!("{ROOT_LOCK} is current"))
            }
            Ok(Freshness::Absent) => Outcome::Missing,
            Ok(Freshness::Stale { code }) => Outcome::Stale(code),
            Err(error) => Outcome::Failed(format!("{ROOT_LOCK} not checked: {error}")),
        }
    } else {
        match dx_process::root_lock::refresh(runner, workspace, &head) {
            Ok(RootLock::Rewritten) => {
                Outcome::Done(CODE_LOCK_UPDATED, format!("updated {ROOT_LOCK}"))
            }
            Ok(RootLock::Unchanged) => {
                Outcome::Done(CODE_LOCK_CURRENT, format!("{ROOT_LOCK} is current"))
            }
            Ok(RootLock::Absent) => Outcome::Missing,
            Err(error) => Outcome::Failed(format!("{ROOT_LOCK} not updated: {error}")),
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
            CODE_LOCK_MISSING,
            &format!("{ROOT_LOCK} does not exist"),
        ),
        Outcome::Stale(code) => operational(
            invocation,
            out,
            err,
            CODE_LOCK_STALE,
            &format!(
                "{ROOT_LOCK} is stale: bazel mod deps --lockfile_mode=error exited {code}; run dx lock"
            ),
        ),
        Outcome::Failed(message) => operational(invocation, out, err, CODE_LOCK_FAILED, &message),
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;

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
        std::fs::read_to_string(harness.workspace.join("MODULE.bazel.lock")).expect("lock")
    }

    #[test]
    fn check_fails_a_stale_lock_and_never_writes() {
        let harness = lock_workspace("lock-check-stale", "fresh\n");
        let (code, out, err) = harness.run(&["lock", "--check"]);
        assert_eq!(code, 1, "{out}{err}");
        assert!(err.contains("lock_stale"), "{err}");
        assert_eq!(lock_text(&harness), "kept\n");
        let argvs = module_argvs(&harness);
        assert_eq!(argvs.len(), 1, "{argvs:?}");
        assert!(argvs[0].iter().any(|arg| arg == "--lockfile_mode=error"));
    }

    #[test]
    fn check_passes_a_current_lock() {
        let harness = lock_workspace("lock-check-current", "kept\n");
        let (code, out, err) = harness.run(&["lock", "--check"]);
        assert_eq!(code, 0, "{out}{err}");
        assert!(out.contains("is current"), "{out}");
        assert_eq!(lock_text(&harness), "kept\n");
    }

    #[test]
    fn check_reports_json_for_both_outcomes() {
        for (recorded, want, code_name) in
            [("kept\n", 0, "lock_current"), ("fresh\n", 1, "lock_stale")]
        {
            let harness = lock_workspace(&format!("lock-check-json-{code_name}"), recorded);
            let (code, out, err) = harness.run(&["lock", "--check", "--output=json"]);
            assert_eq!(code, want, "{out}{err}");
            assert!(out.contains("\"command_started\""), "{out}");
            assert!(out.contains(&format!("\"code\":\"{code_name}\"")), "{out}");
        }
    }

    #[test]
    fn lock_updates_with_the_update_lockfile_mode() {
        let harness = lock_workspace("lock-update", "fresh\n");
        let (code, out, err) = harness.run(&["lock"]);
        assert_eq!(code, 0, "{out}{err}");
        let argvs = module_argvs(&harness);
        assert_eq!(argvs.len(), 1, "{argvs:?}");
        assert!(argvs[0].iter().any(|arg| arg == "--lockfile_mode=update"));
    }

    #[test]
    fn a_missing_lock_fails_both_modes_without_running_bazel() {
        for words in [&["lock"][..], &["lock", "--check"][..]] {
            let harness = Harness::new("lock-missing");
            harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
            let (code, out, err) = harness.run(words);
            assert_eq!(code, 1, "{words:?}: {out}{err}");
            assert!(err.contains("lock_missing"), "{err}");
            assert!(module_argvs(&harness).is_empty());
        }
    }
}
