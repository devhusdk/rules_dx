use super::exit_and_witness::GazelleWrites;
use super::lock_wiring::module_lock_workspace;
use super::*;
use dx_test_scratch::dx_module;

const TARGETS: [&str; 2] = ["//tools:update", "//docs:update"];

fn workspace(name: &str, mode: &str) -> Harness {
    let harness = module_lock_workspace(name, mode, "{}\n");
    harness.write_source("sub/BUILD.bazel", "");
    harness.write_source(
        "MODULE.bazel",
        &dx_module(&format!("dx.settings(generate_targets = {TARGETS:?})")),
    );
    harness
}

struct TargetsDoNotLaunch {
    inner: FakeRunner,
}

impl dx_process::Runner for TargetsDoNotLaunch {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        self.inner.pinned_tool(var)
    }

    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        if argv
            .last()
            .is_some_and(|last| TARGETS.contains(&last.as_str()))
        {
            return Err(io::Error::other("no such launcher"));
        }
        self.inner.run(argv, cwd, env)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

fn runs(harness: &Harness) -> Vec<String> {
    harness
        .build_argv
        .borrow()
        .iter()
        .filter_map(|argv| argv.last())
        .filter(|last| TARGETS.contains(&last.as_str()))
        .cloned()
        .collect()
}

#[test]
fn only_an_apply_at_the_root_runs_the_configured_targets() {
    for (name, mode, words, want) in [
        (
            "apply",
            "default",
            &["generate", "--apply"][..],
            &TARGETS[..],
        ),
        ("check", "check", &["generate"], &[]),
        (
            "below",
            "default",
            &["generate", "--apply", "//sub/..."],
            &[],
        ),
    ] {
        let harness = workspace(&format!("generate-targets-{name}"), mode);
        let (code, out, err) = harness.run(words);
        assert_eq!(code, 0i32, "{name}: {out}{err}");
        assert_eq!(runs(&harness), want, "{name}");
    }
}

#[test]
fn the_targets_run_between_gazelle_and_the_module_lock() {
    let harness = workspace("generate-targets-order", "default");
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let env = harness.seen_env.borrow();
    let argvs = harness.build_argv.borrow();
    let gazelle = env
        .iter()
        .position(|vars| vars.iter().any(|var| var.0 == GENERATE_ENV_INTENDED));
    let target = argvs
        .iter()
        .position(|argv| argv.last().is_some_and(|last| last == TARGETS[0]));
    let lock = argvs
        .iter()
        .position(|argv| argv.iter().any(|arg| arg == "mod"));
    assert!(gazelle.is_some(), "{argvs:?}");
    assert!(gazelle < target, "{argvs:?}");
    assert!(target < lock, "{argvs:?}");
}

#[test]
fn a_failed_target_fails_the_run_and_the_next_one_still_runs() {
    let mut harness = workspace("generate-targets-failed", "default");
    harness.generate_code = Some(0i32);
    harness.app_code = Some(4i32);
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(runs(&harness), TARGETS);
    assert_eq!(
        dx_notes(&err),
        TARGETS.map(|target| format!("generate_targets: {target} exited 4"))
    );
}

#[test]
fn the_targets_do_not_run_after_a_failed_gazelle() {
    let mut harness = workspace("generate-targets-gazelle-failed", "default");
    harness.intended = Some(intended_witness_failed("default", ""));
    harness.generate_code = Some(1i32);
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(runs(&harness), Vec::<String>::new());
}

#[test]
fn an_incompatible_target_is_skipped_with_a_notice() {
    let mut harness = workspace("generate-targets-incompatible", "default");
    harness.generate_code = Some(0i32);
    harness.app_code = Some(1i32);
    for target in TARGETS {
        harness
            .query
            .script_stdout(&format!("@@{target} incompatible\n"));
    }
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(runs(&harness), TARGETS);
    assert_eq!(
        dx_notes(&err),
        TARGETS.map(|target| format!(
            "generate_targets: {target} not run: it is incompatible with this platform"
        ))
    );
}

const INVALID: &str = "dx.settings(generate_targets = [\"tools:update\"])";

#[test]
fn an_invalid_setting_stops_the_run_before_gazelle() {
    let harness = workspace("generate-targets-invalid", "default");
    harness.write_source("MODULE.bazel", &dx_module(INVALID));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 2i32, "{out}{err}");
    assert!(err.contains("invalid_config: MODULE.bazel:2:"), "{err}");
    assert!(harness.build_argv.borrow().is_empty(), "{err}");
}

#[test]
fn a_setting_that_breaks_during_the_run_fails_the_apply() {
    let harness = workspace("generate-targets-broken", "default");
    let runner = GazelleWrites {
        file: "MODULE.bazel",
        inner: harness.runner(),
        text: &dx_module(INVALID),
        workspace: &harness.workspace,
    };
    let mut err = Vec::new();
    let code = harness.run_streams(
        &invocation(&["generate", "--apply"]),
        &runner,
        &mut Vec::new(),
        &mut err,
    );
    let text = String::from_utf8_lossy(&err);
    assert_eq!(code, 1i32, "{text}");
    assert_eq!(runs(&harness), Vec::<String>::new());
    assert!(
        text.contains("generate_targets not run: MODULE.bazel:2:"),
        "{text}"
    );
}

#[test]
fn json_output_reports_a_failed_target_as_a_wiring_notice() {
    let mut harness = workspace("generate-targets-json", "default");
    harness.generate_code = Some(0i32);
    harness.app_code = Some(4i32);
    let (code, out, err) = harness.run(&["generate", "--apply", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let stream = Stream::of(&out);
    assert_eq!(stream.finished()["exit_code"], 1i32, "{out}");
    let messages: Vec<_> = events_of_kind(&stream.0, "notice")
        .into_iter()
        .filter(|notice| notice["code"] == "wiring_failed")
        .map(|notice| notice["message"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        messages,
        TARGETS.map(|target| format!("generate_targets: {target} exited 4"))
    );
}

#[test]
fn a_target_that_does_not_launch_fails_the_apply() {
    let harness = workspace("generate-targets-launch", "default");
    let runner = TargetsDoNotLaunch {
        inner: harness.runner(),
    };
    let mut err = Vec::new();
    let code = harness.run_streams(
        &invocation(&["generate", "--apply"]),
        &runner,
        &mut Vec::new(),
        &mut err,
    );
    let text = String::from_utf8_lossy(&err);
    assert_eq!(code, 1i32, "{text}");
    assert_eq!(
        dx_notes(&text),
        TARGETS.map(|target| format!("generate_targets: {target}: no such launcher"))
    );
}
