use super::runners::FailAt;
use super::runners::Rewrite;
use crate::test_support::Harness;
use alloc::collections::BTreeSet;
use alloc::rc::Rc;
use core::cell::Cell;
use core::cell::RefCell;
use dx_cli_testing::FakeRunner;
use dx_cli_testing::LAST_EVENT;
use dx_cli_testing::SeenEnv;
use dx_cli_testing::applies_generation;
use dx_cli_testing::check_kind;
use dx_cli_testing::encode_bep;
use dx_cli_testing::failed_target;
use dx_cli_testing::intended_witness;
use dx_cli_testing::invocation;
use dx_cli_testing::result_groups;
use dx_cli_testing::settled_witness;
use dx_error::code::ErrorCode;
use dx_plan::args::Invocation;
use dx_plan::plan::GENERATE_ENV_INTENDED;
use dx_process::ChildStatus;
use dx_process::Runner;
use serde_json::Value;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process;

pub(super) fn start_from_commit(
    harness: &Harness,
    key: &'static str,
    files: &[(&str, &str)],
) -> String {
    let repository = dx_testing::cached_tree(key, |root| {
        dx_testing::empty_git_repo(root);
        for &(rel, text) in files {
            dx_testing::write(&root.join(rel), text);
        }
        for args in [
            &["add", "-A"][..],
            &["commit", "-q", "--allow-empty", "-m", "base"],
        ] {
            let _done = dx_test_git::git_ok(root, root, args);
        }
    });
    dx_testing::copy_tree(repository, &harness.workspace);
    let head = harness.workspace.join(".git/refs/heads/main");
    dx_testing::read(&head).trim().to_owned()
}

pub(super) fn start_from_empty_commit(harness: &Harness) -> String {
    start_from_commit(harness, "dx-exec-check-test-empty-commit-", &[])
}

pub(super) struct RewriteOnWrite {
    pub(super) capture: PathBuf,
    pub(super) done: bool,
    pub(super) out: Vec<u8>,
    pub(super) rewrite: Rewrite,
}

impl Write for RewriteOnWrite {
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.done && self.capture.exists() {
            self.done = true;
            self.rewrite.apply(&self.capture);
        }
        self.out.write(buf)
    }
}

pub(super) struct StagedRunner {
    pub(super) apply_files: Vec<(PathBuf, Vec<u8>)>,
    pub(super) apply_intended: Option<Vec<u8>>,
    pub(super) bep_lines: Vec<String>,
    pub(super) build_argv: Rc<RefCell<Vec<Vec<String>>>>,
    pub(super) clean_files: Vec<(PathBuf, Vec<u8>)>,
    pub(super) clean_from: usize,
    pub(super) code: Option<i32>,
    pub(super) launches: Cell<usize>,
    pub(super) quality_launches: Cell<usize>,
    pub(super) seen_env: SeenEnv,
    pub(super) vars: Vec<(OsString, OsString)>,
    pub(super) verify_files: Vec<(PathBuf, Vec<u8>)>,
    pub(super) verify_from: usize,
    pub(super) verify_intended: Option<Vec<u8>>,
}

impl StagedRunner {
    pub(super) fn clean_after_format(&mut self) {
        self.clean_files = clean_results(&self.apply_files);
        self.clean_from = 1;
    }
}

pub(super) fn clean_results(artifacts: &[(PathBuf, Vec<u8>)]) -> Vec<(PathBuf, Vec<u8>)> {
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    artifacts
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect()
}

impl Runner for StagedRunner {
    fn run(&self, argv: &[String], _cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let vars: Vec<(String, String)> = env
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        let settles = applies_generation(&vars)
            && self
                .seen_env
                .borrow()
                .last()
                .is_some_and(|earlier| applies_generation(earlier));
        let launch = self.launches.get();
        self.launches
            .set(launch.saturating_add(usize::from(!settles)));
        let generate = env.iter().any(|&(key, _)| key == GENERATE_ENV_INTENDED);
        let quality_launch = self.quality_launches.get();
        if !generate {
            self.quality_launches.set(quality_launch.saturating_add(1));
        }
        let (files, intended) = if launch >= self.verify_from {
            (&self.verify_files, &self.verify_intended)
        } else if !generate && quality_launch >= self.clean_from {
            (&self.clean_files, &self.apply_intended)
        } else {
            (&self.apply_files, &self.apply_intended)
        };
        for entry in files {
            let (path, bytes) = (&entry.0, &entry.1);
            fs::write(path, bytes)?;
        }
        if let Some(path) = env
            .iter()
            .find_map(|&(key, value)| (key == GENERATE_ENV_INTENDED).then_some(value))
            && let Some(witness) = intended.as_ref()
        {
            if settles {
                fs::write(path, settled_witness(witness))?;
            } else {
                fs::write(path, witness)?;
            }
        }
        self.build_argv.borrow_mut().push(argv.to_vec());
        self.seen_env.borrow_mut().push(vars);
        if let Some(bep) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            fs::write(bep, encode_bep(&self.bep_lines.join("\n"))?)?;
        }
        Ok(ChildStatus::new(self.code, None))
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.vars.clone()
    }
}

pub(super) fn capture_path(harness: &Harness, phase: &str, index: u64) -> PathBuf {
    harness
        .temp
        .join(format!("umbrella-{phase}-{}-{index}.sarif", process::id()))
}

pub(super) fn umbrella_invocation(harness: &Harness, words: &[&str]) -> Invocation {
    let parsed = invocation(words);
    dx_plan::args::apply_here(&parsed, &harness.workspace, &harness.cwd).expect("resolve workspace")
}

pub(super) fn fail_shared_build_under(
    harness: &Harness,
    kind: &str,
    code: i32,
) -> FailAt<FakeRunner> {
    FailAt {
        at: 1,
        bep_line: failed_target(&format!("//test:corpus.{kind}")),
        code,
        inner: harness.runner(),
        launches: Cell::new(0),
    }
}

pub(super) fn umbrella_with_broken_capture(
    harness: Harness,
    rewrite: Rewrite,
    words: &[&str],
) -> (Harness, i32, String, String) {
    let (code, out, err) = run_with_broken_capture(&harness, &harness.runner(), rewrite, words);
    (harness, code, out, err)
}

pub(super) fn run_with_broken_capture<R: Runner>(
    harness: &Harness,
    runner: &R,
    rewrite: Rewrite,
    words: &[&str],
) -> (i32, String, String) {
    let mut out = RewriteOnWrite {
        capture: capture_path(harness, "lint", 2),
        done: false,
        out: Vec::new(),
        rewrite,
    };
    let mut err = Vec::new();
    let inv = umbrella_invocation(harness, words);
    let code = harness.run_streams(&inv, runner, &mut out, &mut err);
    (
        code,
        String::from_utf8(out.out).expect("stdout"),
        String::from_utf8(err).expect("stderr"),
    )
}

pub(super) fn staged_runner(
    harness: &Harness,
    verify_files: Vec<(PathBuf, Vec<u8>)>,
    verify_intended: Option<Vec<u8>>,
    verify_from: usize,
) -> StagedRunner {
    let staged = harness.staged_artifacts();
    let files: Vec<Value> = staged
        .iter()
        .map(|entry| {
            let artifact = &entry.0;
            serde_json::json!({"uri": format!("file://{}", artifact.to_string_lossy())})
        })
        .collect();
    StagedRunner {
        apply_files: staged,
        apply_intended: harness.intended.clone(),
        bep_lines: vec![
            serde_json::json!({
                "id": {"namedSet": {"id": "0"}},
                "namedSetOfFiles": {"files": files},
            })
            .to_string(),
            serde_json::json!({
                "id": {"targetCompleted": {"label": "//test:corpus"}},
                "completed": {
                    "success": true,
                    "outputGroup": result_groups(&["0"]),
                },
            })
            .to_string(),
            LAST_EVENT.to_owned(),
        ],
        build_argv: Rc::clone(&harness.build_argv),
        clean_files: Vec::new(),
        clean_from: verify_from,
        code: Some(0),
        launches: Cell::new(0),
        quality_launches: Cell::new(0),
        seen_env: Rc::clone(&harness.seen_env),
        vars: harness.vars(),
        verify_files,
        verify_from,
        verify_intended,
    }
}

pub(super) fn fix_apply_with_staged_verify(
    harness: &Harness,
    verify_files: Vec<(PathBuf, Vec<u8>)>,
    verify_intended: Option<Vec<u8>>,
    verify_from: usize,
    words: &[&str],
) -> (i32, String, String) {
    let runner = staged_runner(harness, verify_files, verify_intended, verify_from);
    let inv = umbrella_invocation(harness, words);
    harness.execute_with(&inv, &runner)
}

pub(super) fn fix_apply_format_edit_then_verify(
    harness: &Harness,
    verify_files: Vec<(PathBuf, Vec<u8>)>,
    verify_intended: Option<Vec<u8>>,
    verify_from: usize,
    words: &[&str],
) -> (i32, String, String) {
    let mut runner = staged_runner(harness, verify_files, verify_intended, verify_from);
    runner.clean_after_format();
    let inv = umbrella_invocation(harness, words);
    harness.execute_with(&inv, &runner)
}

pub(super) const SHARED_BUILD_LAUNCHES: [&str; 2] = ["generate", "format+lint+typecheck"];

pub(super) fn verified_phases(events: &[Value]) -> Vec<&str> {
    let mut phases: Vec<&str> = Vec::new();
    for phase in events
        .iter()
        .filter_map(|event| event["correlation"].as_str()?.strip_prefix("check/verify/"))
    {
        if !phases.contains(&phase) {
            phases.push(phase);
        }
    }
    phases
}

pub(super) fn launched_phases(harness: &Harness) -> Vec<String> {
    let envs = harness.seen_env.borrow();
    harness
        .build_argv
        .borrow()
        .iter()
        .zip(envs.iter())
        .map(|(argv, env)| {
            if env.iter().any(|entry| entry.0 == GENERATE_ENV_INTENDED) {
                return "generate".to_owned();
            }
            let kinds: BTreeSet<&str> = argv.iter().filter_map(|arg| check_kind(arg)).collect();
            Vec::from_iter(kinds).join("+")
        })
        .collect()
}

pub(super) fn merged_runs(harness: &Harness) -> Vec<Value> {
    let document: Value =
        serde_json::from_slice(&fs::read(harness.workspace.join("out.sarif")).expect("sarif"))
            .expect("SARIF JSON");
    assert_eq!(document["version"], serde_json::json!("2.1.0"));
    assert_eq!(
        document["$schema"],
        serde_json::json!("https://json.schemastore.org/sarif-2.1.0.json")
    );
    document["runs"].as_array().expect("runs").clone()
}

pub(super) fn collection_failed(message: &str) -> String {
    format!(
        "dx: collection_failed: {message}\n{}\n{}\n",
        ErrorCode::CollectionFailed.explanation(),
        ErrorCode::CollectionFailed.next()
    )
}

pub(super) fn without_phase_noise(err: &str) -> String {
    err.lines()
        .filter(|line| *line != "no findings in 1 target(s)" && !line.starts_with("dx: phase "))
        .flat_map(|line| [line, "\n"])
        .collect()
}

pub(super) fn refused_format(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.write_source("src/a.py", "z = 2\n");
    harness
}

pub(super) fn partial_failure_harness(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness
}
