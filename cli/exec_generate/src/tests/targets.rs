use super::lock_wiring::module_lock_workspace;
use super::*;

const TARGETS: [&str; 2] = ["//tools:update", "//docs:update"];

fn workspace(name: &str, mode: &str) -> Harness {
    let harness = module_lock_workspace(name, mode, "{}\n");
    harness.write_source("sub/BUILD.bazel", "");
    harness.write_source("dx.toml", &format!("[generate]\ntargets = {TARGETS:?}\n"));
    harness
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
        TARGETS.map(|target| format!("[generate] target {target} exited 4"))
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
