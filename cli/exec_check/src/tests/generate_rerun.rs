use super::runners::FailAt;
use super::runners::FailFrom;
use super::support::clean_results;
use super::support::fix_apply_format_edit_then_verify;
use super::support::launched_phases;
use super::support::partial_failure_harness;
use super::support::refused_format;
use super::support::staged_runner;
use super::support::umbrella_invocation;
use crate::test_support::Harness;
use alloc::collections::BTreeSet;
use core::cell::Cell;
use dx_cli_testing::LAST_EVENT;
use dx_cli_testing::RENDERED_E0308;
use dx_cli_testing::encode_bep;
use dx_cli_testing::events_of_kind;
use dx_cli_testing::failed_action;
use dx_cli_testing::intended_modify;
use dx_cli_testing::intended_witness;
use dx_cli_testing::json_events;
use dx_cli_testing::stderr_file;
use dx_plan::plan::{GENERATE_ENV_DROP_DEPS, GENERATE_ENV_INTENDED, GENERATE_ENV_MODE};
use dx_process::ChildStatus;
use dx_process::Runner;
use serde_json::Value;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

struct StaleBuild<R> {
    apply_witness: Vec<u8>,
    bep_line: String,
    build: PathBuf,
    fixed: Vec<u8>,
    generate_launches: Cell<usize>,
    inner: R,
    source: &'static str,
}

impl<R: Runner> Runner for StaleBuild<R> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let status = self.inner.run(argv, cwd, env)?;
        if let Some(path) = env
            .iter()
            .find_map(|&(key, value)| (key == GENERATE_ENV_INTENDED).then_some(value))
        {
            let launch = self.generate_launches.get();
            self.generate_launches.set(launch + 1);
            if launch == 0 {
                fs::write(&self.build, &self.fixed)?;
                fs::write(path, &self.apply_witness)?;
            } else {
                let mode = env
                    .iter()
                    .find_map(|&(key, value)| (key == GENERATE_ENV_MODE).then_some(value))
                    .unwrap_or("check");
                fs::write(path, intended_witness(mode, true, "", ""))?;
            }
            return Ok(status);
        }
        let build = fs::read_to_string(&self.build).unwrap_or_default();
        if build.contains(self.source) {
            return Ok(status);
        }
        if let Some(bep) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            fs::write(
                bep,
                encode_bep(&format!("{}\n{LAST_EVENT}", self.bep_line))?,
            )?;
        }
        Ok(ChildStatus::exited(1))
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

fn started_phases(events: &[Value]) -> Vec<String> {
    events_of_kind(events, "phase_started")
        .iter()
        .map(|event| event["phase"].as_str().expect("phase").to_owned())
        .collect()
}

fn intended_paths(harness: &Harness) -> Vec<String> {
    harness
        .seen_env
        .borrow()
        .iter()
        .flatten()
        .filter(|&entry| {
            let key = &entry.0;
            key == GENERATE_ENV_INTENDED
        })
        .map(|entry| {
            let value = &entry.1;
            value.clone()
        })
        .collect()
}

#[test]
fn only_an_applied_check_drops_unneeded_deps() {
    for (args, drops) in [
        (&["check"][..], 0usize),
        (&["check", "--apply"][..], 1usize),
    ] {
        let harness = Harness::umbrella_clean("umbrella-drop-deps");
        let (_, out, err) = harness.run(args);
        assert_ne!(intended_paths(&harness).len(), 0usize, "{out}{err}");
        let seen = harness.seen_env.borrow();
        let dropped = seen
            .iter()
            .filter(|vars| vars.iter().any(|pair| pair.0 == GENERATE_ENV_DROP_DEPS))
            .count();
        assert_eq!(dropped, drops, "{args:?}: {seen:?}");
    }
}

#[test]
fn fix_apply_generates_srcs_before_quality_builds_a_new_source() {
    let mut harness = Harness::umbrella_clean("umbrella-fix-new-source");
    let stale = b"rust_library(srcs = [\"lib.rs\"])\n";
    let fixed = b"rust_library(srcs = [\"foo.rs\", \"lib.rs\"])\n".to_vec();
    harness.write_source("src/foo.rs", "pub fn foo() {}\n");
    harness.write_source(
        "src/BUILD.bazel",
        core::str::from_utf8(stale).expect("utf8"),
    );
    harness.intended = None;
    let uri = stderr_file(&harness, "foo-rustc", RENDERED_E0308);
    let runner = StaleBuild {
        inner: harness.runner(),
        build: harness.workspace.join("src/BUILD.bazel"),
        fixed: fixed.clone(),
        source: "foo.rs",
        apply_witness: intended_witness(
            "default",
            true,
            &intended_modify("src/BUILD.bazel", stale, &fixed),
            "",
        ),
        bep_line: failed_action("//src:lib", "c1", "Rustc", "out/lib.rlib", &uri),
        generate_launches: Cell::new(0),
    };
    let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/BUILD.bazel")).expect("BUILD"),
        fixed
    );
    let events = json_events(&out);
    assert_eq!(
        started_phases(&events),
        vec!["generate", "format", "lint", "typecheck"],
        "{out}"
    );
    assert_eq!(
        runner.generate_launches.get(),
        3,
        "apply, the run that finds nothing left, and the re-check"
    );
}

#[test]
fn fix_apply_reruns_generate_only_after_a_quality_write() {
    let harness = partial_failure_harness("umbrella-fix-rerun-json");
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let verify_files: Vec<(PathBuf, Vec<u8>)> = harness
        .staged_artifacts()
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    let (code, out, err) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        4,
        &["check", "--apply", "--output=json"],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(
        started_phases(&events),
        vec!["generate", "format", "lint", "typecheck", "rerun/generate"],
        "{out}"
    );
    let rerun: Vec<&Value> = events
        .iter()
        .filter(|event| event["correlation"] == "check/rerun/generate")
        .collect();
    assert!(!rerun.is_empty(), "{out}");
    assert!(
        rerun.iter().all(|event| event["phase"] == "rerun/generate"),
        "{out}"
    );
    assert!(
        events_of_kind(&events, "notice")
            .iter()
            .all(|notice| notice["code"] != "umbrella_phase_skipped"),
        "{out}"
    );
}

#[test]
fn fix_apply_without_a_write_runs_generate_once() {
    let mut clean = Harness::umbrella_clean("umbrella-no-rerun-clean");
    clean.intended = Some(intended_witness("default", true, "", ""));
    let refused = refused_format("umbrella-no-rerun-refused");
    let findings = Harness::umbrella_findings("umbrella-no-rerun-fix");
    let checked = Harness::umbrella_findings("umbrella-no-rerun-check");
    for (harness, words) in [
        (&clean, &["check", "--apply", "--output=json"][..]),
        (&refused, &["check", "--apply", "--output=json"][..]),
        (&findings, &["check", "//test:corpus", "--output=json"][..]),
        (&checked, &["check", "//test:corpus", "--output=json"][..]),
    ] {
        let (_, out, err) = harness.run(words);
        let events = json_events(&out);
        let started = started_phases(&events);
        assert_eq!(
            &started[..4],
            ["generate", "format", "lint", "typecheck"],
            "{words:?}: {out}{err}"
        );
        assert!(
            !started.iter().any(|phase| phase == "rerun/generate"),
            "{words:?}: {out}"
        );
        assert!(!out.contains("rerun/generate"), "{words:?}: {out}");
    }
}

#[test]
fn check_apply_reruns_generate_after_a_lint_compile_error() {
    let harness = partial_failure_harness("umbrella-fix-stop-no-rerun");
    let mut staged = staged_runner(
        &harness,
        harness.staged_artifacts(),
        Some(intended_witness("check", true, "", "")),
        4,
    );
    staged.clean_after_format();
    let uri = stderr_file(&harness, "lint-clippy", RENDERED_E0308);
    let runner = FailAt {
        inner: staged,
        at: 2,
        bep_line: failed_action("//app:bin", "c1", "Clippy", "out/bin.clippy", &uri),
        code: 1,
        launches: Cell::new(0),
    };
    let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "format applied before lint stopped the run"
    );
    let events = json_events(&out);
    assert_eq!(
        started_phases(&events),
        vec!["generate", "format", "lint", "rerun/generate"],
        "{out}"
    );
    let skipped: Vec<&str> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_skipped")
        .filter_map(|notice| notice["message"].as_str())
        .collect();
    assert_eq!(
        skipped,
        vec!["typecheck skipped after lint failed to compile"]
    );
    assert_eq!(
        launched_phases(&harness),
        ["generate", "format", "lint+typecheck", "generate"],
        "{out}"
    );
}

#[test]
fn fix_apply_verification_nonces_differ_from_the_rerun() {
    let harness = partial_failure_harness("umbrella-fix-rerun-nonces");
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let verify_files: Vec<(PathBuf, Vec<u8>)> = harness
        .staged_artifacts()
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    let (code, out, err) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        4,
        &["check", "--apply", "--output=text"],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    let paths = intended_paths(&harness);
    assert_eq!(
        paths.len(),
        3,
        "generate, rerun and verify/generate: {paths:?}"
    );
    let distinct: BTreeSet<&String> = paths.iter().collect();
    assert_eq!(distinct.len(), paths.len(), "{paths:?}");
}

#[test]
fn fix_apply_failed_rerun_is_not_rechecked() {
    let harness = partial_failure_harness("umbrella-fix-rerun-fails");
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let mut staged = staged_runner(
        &harness,
        harness
            .staged_artifacts()
            .iter()
            .map(|entry| {
                let path = &entry.0;
                (path.clone(), clean.clone())
            })
            .collect(),
        Some(intended_witness("check", true, "", "")),
        4,
    );
    staged.clean_after_format();
    let runner = FailFrom {
        inner: staged,
        from: 3,
        to: Some(4),
        code: 1,
        launches: Cell::new(0),
    };
    let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=text"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains(
            "verification passed after apply for format; not re-checked, \
             failed during apply: rerun/generate"
        ),
        "{err}"
    );
    assert!(err.contains("rerun/generate failed"), "{err}");
    assert_eq!(
        launched_phases(&harness),
        ["generate", "format", "lint+typecheck", "generate", "format"],
        "verification re-checks format, not the failed rerun: {out}{err}"
    );
}

#[test]
fn a_formatted_manifest_is_locked_again_before_the_checks_that_read_the_lock() {
    let started = |path: &str| {
        let (mut harness, hub) = Harness::composer_lock("umbrella-relock");
        harness.write_source(path, "x = 1\n");
        harness.intended = Some(intended_witness("default", true, "", ""));
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            Harness::result_full(
                vec![],
                vec![],
                vec![harness.replacement_in(path, b"y")],
                vec![],
            ),
        ));
        let mut runner = staged_runner(
            &harness,
            clean_results(&harness.staged_artifacts()),
            Some(intended_witness("check", true, "", "")),
            8,
        );
        runner.clean_after_format();
        let resolver_launches = 2;
        runner.clean_from += resolver_launches;
        let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=json"]);
        let (code, out, err) = harness.execute_with(&inv, &runner);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(
            fs::read(harness.workspace.join(path)).expect("formatted"),
            b"y = 1\n",
            "{out}{err}"
        );
        let resolver = hub.resolver.as_deref().expect("resolver");
        let checked: Vec<bool> = harness
            .resolver_runs(resolver)
            .iter()
            .map(|argv| argv.iter().any(|arg| arg == "--check"))
            .collect();
        assert_eq!(checked, [false, false, true], "{out}{err}");
        started_phases(&json_events(&out))
    };
    assert_eq!(
        started("php/composer.json"),
        ["generate", "format", "rerun/generate", "lint", "typecheck"]
    );
    assert_eq!(
        started("src/a.py"),
        ["generate", "format", "lint", "typecheck", "rerun/generate"]
    );
}
