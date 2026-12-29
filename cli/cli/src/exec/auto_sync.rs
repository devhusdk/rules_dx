use std::io;
use std::io::Write;
use std::path::Path;

use dx_atomic_fs::path_io::read_to_string_if_exists;
use dx_exec_sync::ide_refresh::{self, Failed, Request};
use dx_output::OutputMode;
use dx_plan::args::{Command, Invocation};

use dx_error::notice::NoticeCode;
use dx_exec_core::common::{ActionTally, Env};
use dx_path::state;
use dx_path::state::CURRENT;
use dx_path::state::SETUPS;
use dx_process_core::launcher_argv0;

pub(crate) fn after_success(invocation: &Invocation, env: &mut Env<'_>) {
    let builds = matches!(
        invocation.command,
        Command::Build | Command::Test | Command::Coverage | Command::Run | Command::Check
    );
    let skips = env.ci
        || invocation.quiet
        || invocation.scoped_here
        || invocation.plan_only
        || invocation.platform.is_some();
    if !builds || skips {
        return;
    }
    let workspace = env.workspace;
    if !state::local_dir(workspace)
        .join(SETUPS)
        .join(CURRENT)
        .exists()
    {
        return;
    }
    let before = setup_hex(workspace);
    let mut sync = invocation.clone();
    sync.command = Command::Sync;
    let targets = match read_to_string_if_exists(&state::sync_targets_path(workspace)) {
        Ok(targets) => targets.unwrap_or_default(),
        Err(error) => return warn(env.err, &error.to_string()),
    };
    sync.targets = targets
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    if matches!(
        invocation.command,
        Command::Build | Command::Test | Command::Run
    ) {
        sync.bazel_options
            .insert(0, invocation.build_mode().config_flag());
    }
    sync.reports.clear();
    sync.quiet = true;
    sync.verbose = false;
    sync.output = OutputMode::Text { quiet: true };
    sync.timings = false;
    let actions = ActionTally::default();
    let mut captured = Vec::new();
    let code = dx_exec_sync::execute_managed_setup(
        &sync,
        Env {
            nonce: env.nonce.wrapping_add(1),
            out: &mut io::sink(),
            err: &mut captured,
            actions: &actions,
            ..*env
        },
    );
    if code == 0i32 {
        if setup_hex(workspace) != before {
            dx_output::write_stderr(
                env.err,
                format_args!("dx: synced .cache/dx (codegen changed)\n"),
            );
        }
        return ide_refresh::refresh_and_warn(
            &Request {
                failed: Failed::Keep,
                program: launcher_argv0(),
                query_runner: env.query_runner,
                startup: &invocation.bazel_startup_options,
                tree: env.tree,
                vars: env.runner.vars(),
            },
            OutputMode::Text { quiet: false },
            true,
            &mut io::sink(),
            env.err,
        );
    }
    let captured_2 = String::from_utf8_lossy(&captured);
    let message = captured_2
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(
            || format!("sync build exited {code}"),
            |line| line.strip_prefix("dx: ").unwrap_or(line).to_owned(),
        );
    warn(env.err, &message);
}

fn setup_hex(workspace: &Path) -> Option<String> {
    dx_setup::read_current_pair(workspace)
        .ok()
        .flatten()
        .map(|pair| dx_setup::setup_hex(&pair))
}

fn warn(err: &mut dyn Write, message: &str) {
    dx_output::write_stderr(
        err,
        format_args!(
            "dx: warning: {}: {message}; next: dx sync\n",
            NoticeCode::SyncFailed.name()
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use dx_testing::cli::graph_rule_from;
    use std::fs;

    fn is_sync(argv: &[String]) -> bool {
        argv.iter()
            .any(|arg| arg.contains(dx_codegen::OUTPUT_GROUP))
    }

    fn syncs(harness: &Harness) -> usize {
        harness
            .build_argv
            .borrow()
            .iter()
            .filter(|argv| is_sync(argv))
            .count()
    }

    fn synced(name: &str) -> Harness {
        let harness = Harness::new(name);
        let (code, out, err) = harness.run(&["sync"]);
        assert_eq!(code, 0i32, "{out}{err}");
        harness.build_argv.borrow_mut().clear();
        harness
    }

    #[test]
    fn a_build_in_a_synced_workspace_syncs_after_the_build() {
        let harness = synced("auto-sync-unchanged");
        let (code, out, err) = harness.run(&["build"]);
        assert_eq!(code, 0i32, "{out}{err}");
        let argv = harness.build_argv.borrow().clone();
        assert_eq!(argv.len(), 2, "{argv:?}");
        assert!(!is_sync(&argv[0]) && is_sync(&argv[1]), "{argv:?}");
        assert!(!err.contains("synced"), "{err}");
    }

    #[test]
    fn the_sync_builds_in_the_mode_of_the_build_it_follows() {
        let modes = |argv: &[String]| -> Vec<String> {
            argv.iter()
                .filter(|arg| arg.starts_with("--config="))
                .cloned()
                .collect()
        };
        for (words, mode) in [
            (vec!["build"], "--config=dx_build_dev"),
            (vec!["build", "--debug"], "--config=dx_build_debug"),
            (vec!["build", "--release"], "--config=dx_build_release"),
        ] {
            let harness = synced("auto-sync-mode");
            let (code, out, err) = harness.run(&words);
            assert_eq!(code, 0i32, "{words:?}: {out}{err}");
            let argv = harness.build_argv.borrow();
            let built: Vec<Vec<String>> = argv.iter().map(|argv| modes(argv)).collect();
            assert_eq!(built, [[mode], [mode]], "{words:?}: {argv:?}");
        }
    }

    #[test]
    fn a_dry_run_does_not_sync() {
        let harness = synced("auto-sync-plan-only");
        let (code, out, err) = harness.run(&["build", "--plan-only", "//..."]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(syncs(&harness), 0);
    }

    #[test]
    fn a_changed_setup_is_announced() {
        let harness = Harness::new("auto-sync-changed");
        drop(commit_clean_pair(&harness, 'a', 'b'));
        let (code, out, err) = harness.run(&["build"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(syncs(&harness), 1);
        assert!(
            err.contains("dx: synced .cache/dx (codegen changed)"),
            "{err}"
        );
    }

    #[test]
    fn json_output_keeps_the_sync_off_stdout() {
        let harness = Harness::new("auto-sync-json");
        drop(commit_clean_pair(&harness, 'a', 'b'));
        let (code, out, err) = harness.run(&["build", "--output=json"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(syncs(&harness), 1);
        assert!(err.contains("dx: synced .cache/dx"), "{err}");
        let events = json_events(&out);
        let kinds = event_kinds(&events);
        assert_eq!(
            kinds.iter().rposition(|kind| *kind == "command_started"),
            Some(0),
            "one command_started, first: {out}"
        );
        assert_eq!(kinds.last(), Some(&"command_finished"), "{out}");
    }

    #[test]
    fn a_failed_sync_warns_without_failing_the_command() {
        let mut harness = Harness::new("auto-sync-fails");
        drop(commit_clean_pair(&harness, 'a', 'b'));
        harness.launch_codes = vec![0i32, 1i32];
        let (code, out, err) = harness.run(&["build"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(syncs(&harness), 1);
        assert!(
            matches!(
                stderr_diagnostics(&err)[..],
                [("sync_failed", message)] if message.ends_with("; next: dx sync")
            ),
            "{err}"
        );

        harness.build_argv.borrow_mut().clear();
        harness.launch_codes = vec![0i32, 1i32];
        let (code_2, out_2, err_2) = harness.run(&["build"]);
        assert_eq!(code_2, 0i32, "{out_2}{err_2}");
        assert_eq!(syncs(&harness), 1);
        assert!(
            matches!(stderr_diagnostics(&err_2)[..], [("sync_failed", _)]),
            "{err_2}"
        );
    }

    #[test]
    fn a_failed_editor_refresh_is_announced_and_reported_once_until_the_next_sync() {
        let harness = synced("auto-sync-ide");
        harness.write_source("stray.go", "");
        harness.query.stand_rules(
            0,
            &[graph_rule_from(
                "//:app",
                "@@rules_dx+//typescript/private:defs.bzl%ts_project",
                &[],
            )],
        );
        let (code, out, err) = harness.run(&["build"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(
            err.matches("updating the editor files for typescript")
                .count(),
            1,
            "{err}"
        );
        assert!(
            matches!(
                stderr_diagnostics(&err)[..],
                [.., ("ide_refresh_failed", message)] if message.ends_with("; next: dx sync")
            ),
            "{err}"
        );

        let (code_2, _, err_2) = harness.run(&["build"]);
        assert_eq!(code_2, 0i32, "{err_2}");
        assert!(
            !err_2.contains("editor files") && !err_2.contains("ide_refresh_failed"),
            "{err_2}"
        );

        let (code_3, _, err_3) = harness.run(&["sync"]);
        assert_eq!(code_3, 0i32, "{err_3}");
        assert!(err_3.contains("ide_refresh_failed"), "{err_3}");
    }

    #[test]
    fn an_unreadable_graph_warns_and_keeps_the_editor_files() {
        let harness = synced("auto-sync-graph");
        let editor_files = harness.workspace.join(".cache/dx/ide");
        let kept = editor_files.join("go/driver");
        fs::remove_dir_all(&editor_files).expect("forget the last refresh");
        harness.write_source(".cache/dx/ide/go/driver", "");
        harness.write_source("app/BUILD.bazel", "broken(\n");
        harness.query.stand_rules(1, &[]);
        let (code, out, err) = harness.run(&["build"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            matches!(stderr_diagnostics(&err)[..], [.., ("sync_failed", _)]),
            "{err}"
        );
        assert!(kept.exists());

        harness.write_source("app/BUILD.bazel", "");
        harness.query.stand_rules(0, &[]);
        let (code_2, _, err_2) = harness.run(&["build"]);
        assert_eq!(code_2, 0i32, "{err_2}");
        assert!(!err_2.contains("ide_refresh_failed"), "{err_2}");
        assert!(!kept.exists());
    }

    #[test]
    fn unreadable_sync_targets_warn_without_a_sync() {
        let harness = synced("auto-sync-targets");
        let targets = dx_path::state::sync_targets_path(&harness.workspace);
        drop(fs::remove_file(&targets));
        fs::create_dir_all(&targets).expect("a directory as the target list");
        let (code, out, err) = harness.run(&["build"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(syncs(&harness), 0);
        let expected = format!("cannot read {}: ", targets.display());
        assert!(
            matches!(
                stderr_diagnostics(&err)[..],
                [("sync_failed", message)] if message.starts_with(&expected)
            ),
            "{err}"
        );
    }

    #[test]
    fn ci_quiet_quality_other_platforms_and_unsynced_workspaces_never_sync() {
        let harness = Harness::new("auto-sync-ci");
        drop(commit_clean_pair(&harness, 'a', 'b'));
        let (code, _, err) = harness.run_with_ci(&["build"], true);
        assert_eq!(code, 0i32, "{err}");
        let (code_3, _, err_3) = harness.run(&["build", "--quiet"]);
        assert_eq!(code_3, 0i32, "{err_3}");
        let (code_4, _, err_4) = harness.run(&["build", "--platform=linux_arm64"]);
        assert_eq!(code_4, 0i32, "{err_4}");
        drop(harness.run(&["lint"]));
        assert_eq!(syncs(&harness), 0);

        let fresh = Harness::new("auto-sync-no-current");
        let (code_2, _, err_2) = fresh.run(&["build"]);
        assert_eq!(code_2, 0i32, "{err_2}");
        assert_eq!(fresh.build_argv.borrow().len(), 1);
    }
}
