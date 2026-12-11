use super::super::test_support::{
    AspectRunner, FORMAT_ASPECT, FakeRunner, Harness, LAST_EVENT, LINT_ASPECT, RENDERED_E0308,
    SeenEnv, TYPECHECK_ASPECT, TestResultArgs, aspect_events, build_metrics_line, encode_bep,
    event, events_of_kind, failed_action, failed_target, finished_actions, graph_rule,
    intended_modify, intended_witness, intended_witness_failed, invocation, json_events,
    stderr_file, temp_dir, test_result_full_line, write_bep_artifact,
};
use super::*;
use alloc::collections::BTreeMap;
use alloc::collections::BTreeSet;
use alloc::rc::Rc;
use core::cell::{Cell, RefCell};
use core::slice;
use dx_plan::args::AffectedHandoff;
use dx_plan::args::BuildMode;
use dx_plan::plan::BAZEL_SETTINGS;
use dx_plan::plan::GENERATE_ENV_INTENDED;
use dx_plan::plan::GENERATE_ENV_SCOPE;
use dx_plan::plan::WorkflowVerb;
use dx_plan::reports;
use dx_plan::resolve::ResolvedScope;
use dx_plan::resolve::SelectionContext;
use dx_process::ChildStatus;
use dx_process_core::capture::DEFAULT_TIMEOUT;
use quality_result::proto::Convergence;
use std::io;
use std::process;

const NOT_CONVERGED: &str = "dx: not_converged: //test:corpus did not converge: \
                             OSCILLATION after 2 round(s) of lint-tool";
const BES_EVENTS: &str = concat!(
    r#"{"id":{"started":{}},"started":{"uuid":"inv-42"}}"#,
    "\n",
    r#"{"id":{"optionsParsed":{}},"optionsParsed":{"cmdLine":["--bes_backend=grpcs://bes.example.com","--bes_header=x-api-key=hunter2","--bes_results_url=https://app.example.com/invocation/"]}}"#,
);

const COMMITS_ON: &str = "schema_version = 1\n[check]\ncommits = \"conventional\"\n";
const PATCHED_MODULE: &str = "single_version_override(\n    module_name = \"m\",\n    patch_strip = 1,\n    patches = [\"//patches/m:a.patch\"],\n    version = \"1.0.0\",\n)\n";

#[derive(Clone, Copy)]
enum Rewrite {
    Block,
    Bytes(&'static [u8]),
    Remove,
}

impl Rewrite {
    fn apply(self, path: &Path) {
        match self {
            Self::Block => {
                fs::remove_file(path).expect("remove capture");
                fs::create_dir_all(path).expect("capture directory");
            }
            Self::Bytes(payload) => {
                fs::write(path, payload).expect("rewrite capture");
            }
            Self::Remove => {
                fs::remove_file(path).expect("remove capture");
            }
        }
    }
}

struct FailFrom<R> {
    code: i32,
    from: usize,
    inner: R,
    launches: Cell<usize>,
    to: Option<usize>,
}

impl<R: Runner> Runner for FailFrom<R> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let launch = self.launches.get();
        self.launches.set(launch.saturating_add(1));
        let status = self.inner.run(argv, cwd, env)?;
        if launch >= self.from && self.to.is_none_or(|to| launch < to) {
            return Ok(ChildStatus::exited(self.code));
        }
        Ok(status)
    }
}

struct FailAt<R> {
    at: usize,
    bep_line: String,
    code: i32,
    inner: R,
    launches: Cell<usize>,
}

impl<R: Runner> Runner for FailAt<R> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let launch = self.launches.get();
        self.launches.set(launch.saturating_add(1));
        let status = self.inner.run(argv, cwd, env)?;
        if launch != self.at {
            return Ok(status);
        }
        if let Some(bep) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            let mut bytes = encode_bep(&self.bep_line)?;
            bytes.extend(fs::read(bep).unwrap_or_default());
            fs::write(bep, bytes)?;
        }
        Ok(ChildStatus::exited(self.code))
    }
}

struct RewriteCapture<R> {
    capture: PathBuf,
    done: Cell<bool>,
    inner: R,
    rewrite: Rewrite,
}

impl<R: Runner> Runner for RewriteCapture<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let status = self.inner.run(argv, cwd, env)?;
        if !self.done.get() && self.capture.exists() {
            self.done.set(true);
            self.rewrite.apply(&self.capture);
        }
        Ok(status)
    }
}

struct RewriteOnWrite {
    capture: PathBuf,
    done: bool,
    out: Vec<u8>,
    rewrite: Rewrite,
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

struct StagedRunner {
    apply_files: Vec<(PathBuf, Vec<u8>)>,
    apply_intended: Option<Vec<u8>>,
    bep_lines: Vec<String>,
    clean_files: Vec<(PathBuf, Vec<u8>)>,
    clean_from: usize,
    code: Option<i32>,
    launches: Cell<usize>,
    quality_launches: Cell<usize>,
    seen_env: SeenEnv,
    verify_files: Vec<(PathBuf, Vec<u8>)>,
    verify_from: usize,
    verify_intended: Option<Vec<u8>>,
}

impl Runner for StagedRunner {
    fn run(&self, argv: &[String], _cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let launch = self.launches.get();
        self.launches.set(launch.saturating_add(1));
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
            fs::write(path, witness)?;
        }
        self.seen_env.borrow_mut().push(
            env.iter()
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        );
        if let Some(bep) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            fs::write(bep, encode_bep(&self.bep_lines.join("\n"))?)?;
        }
        Ok(ChildStatus::new(self.code, None))
    }
}

struct Upstream<R> {
    code: i32,
    inner: R,
    json: &'static str,
}

impl<R: Runner> Runner for Upstream<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        match argv.iter().skip_while(|arg| *arg != "--released").nth(1) {
            Some(file) => {
                fs::write(file, self.json)?;
                Ok(ChildStatus::exited(self.code))
            }
            None => self.inner.run(argv, cwd, env),
        }
    }
}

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
                fs::write(path, intended_witness("check", true, "", ""))?;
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
}

fn setting_args(argv: &[String]) -> BTreeSet<String> {
    argv.iter()
        .filter(|arg| arg.starts_with("--@"))
        .cloned()
        .collect()
}

#[test]
fn umbrella_phases_and_test_share_the_bazel_settings() {
    let resolved = ResolvedScope {
        excluded: Vec::new(),
        kept: Vec::new(),
        scope: dx_process::Scope::Repository,
        targets: Vec::new(),
    };
    let shared: BTreeSet<String> = BAZEL_SETTINGS.iter().map(ToString::to_string).collect();
    let mut argvs = Vec::new();
    for phase in UMBRELLA_PHASES {
        let plan = if phase == Command::Generate {
            dx_plan::plan::plan_generate(&resolved, &[], true, &[], Some("/tmp/dx.patch"))
        } else {
            dx_plan::plan::plan_build(phase, &resolved, &[], "/tmp/bep.json", &[])
        };
        argvs.push((format!("{phase:?}"), plan.expect("phase plan").argv));
    }
    let docs =
        dx_plan::plan::plan_docs(&resolved, &[], "/tmp/bep.json", &[], None).expect("docs plan");
    argvs.push(("docs".to_owned(), docs.argv));
    let test = dx_plan::plan::plan_workflow(
        WorkflowVerb::Test,
        &resolved,
        &[],
        Some("/tmp/bep.json"),
        Some(BuildMode::Dev),
        &[],
    )
    .expect("test plan");
    argvs.push(("test".to_owned(), test.argv));
    let build_mode = BuildMode::Dev;
    let label = "//app:bin".to_owned();
    let planned = [
        (
            "run",
            dx_plan::plan::plan_run(&label, &[], &[], build_mode, &[]),
        ),
        (
            "run build",
            dx_plan::plan::plan_run_build(slice::from_ref(&label), &[], build_mode, &[]),
        ),
        (
            "deploy build",
            dx_plan::plan::plan_deploy_build(&label, build_mode, &[]),
        ),
        (
            "deploy run",
            dx_plan::plan::plan_deploy_run(&label, &[], build_mode, &[]),
        ),
    ];
    for (name, plan) in planned {
        argvs.push((name.to_owned(), plan.expect("plan").argv));
    }
    let plan = dx_plan::plan::plan_managed(
        Command::Sync,
        &dx_setup::SetupScope::Repository,
        &[],
        "/tmp/bep.json",
        &[],
    )
    .expect("managed plan");
    argvs.push(("sync".to_owned(), plan.argv));
    let selection = SelectionContext::for_test_execution(BuildMode::Dev, &[], &[]);
    let cquery = selection
        .selection_argv("cquery", &[], "tests(//...)")
        .expect("cquery argv");
    argvs.push(("cquery".to_owned(), cquery));
    for entry in &argvs {
        let (name, argv) = (&entry.0, &entry.1);
        assert_eq!(setting_args(argv), shared, "{name}: {argv:?}");
    }
    let query = selection
        .selection_argv("query", &[], "tests(//...)")
        .expect("query argv");
    assert!(setting_args(&query).is_empty(), "{query:?}");
}

fn capture_path(harness: &Harness, phase: &str, index: u64) -> PathBuf {
    harness
        .temp
        .join(format!("umbrella-{phase}-{}-{index}.sarif", process::id()))
}

fn umbrella_invocation(harness: &Harness, words: &[&str]) -> Invocation {
    let parsed = invocation(words);
    dx_plan::args::apply_here(&parsed, &harness.workspace, &harness.cwd).expect("resolve workspace")
}

fn compile_fail_at_lint(harness: &Harness) -> FailAt<FakeRunner> {
    let uri = stderr_file(harness, "lint-clippy", RENDERED_E0308);
    FailAt {
        at: 2,
        bep_line: failed_action("//app:bin", "c1", "Clippy", "out/bin.clippy", &uri),
        code: 1,
        inner: harness.runner(),
        launches: Cell::new(0),
    }
}

fn fail_shared_build_under(harness: &Harness, aspect: &str, code: i32) -> FailAt<FakeRunner> {
    FailAt {
        at: 1,
        bep_line: failed_target("//app:bin", aspect),
        code,
        inner: harness.runner(),
        launches: Cell::new(0),
    }
}

fn umbrella_with_broken_capture(
    harness: Harness,
    rewrite: Rewrite,
    words: &[&str],
) -> (Harness, i32, String, String) {
    let mut out = RewriteOnWrite {
        capture: capture_path(&harness, "lint", 2),
        done: false,
        out: Vec::new(),
        rewrite,
    };
    let mut err = Vec::new();
    let inv = umbrella_invocation(&harness, words);
    let code = harness.run_streams(&inv, &harness.runner(), &mut out, &mut err);
    (
        harness,
        code,
        String::from_utf8(out.out).expect("stdout"),
        String::from_utf8(err).expect("stderr"),
    )
}

fn staged_runner(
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
                    "outputGroup": [{"name": "dx_results", "fileSets": [{"id": "0"}]}],
                },
            })
            .to_string(),
            LAST_EVENT.to_owned(),
        ],
        clean_files: Vec::new(),
        clean_from: verify_from,
        code: Some(0),
        launches: Cell::new(0),
        quality_launches: Cell::new(0),
        seen_env: Rc::clone(&harness.seen_env),
        verify_files,
        verify_from,
        verify_intended,
    }
}

fn fix_apply_with_staged_verify(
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

fn fix_apply_format_edit_then_verify(
    harness: &Harness,
    verify_files: Vec<(PathBuf, Vec<u8>)>,
    verify_intended: Option<Vec<u8>>,
    verify_from: usize,
    words: &[&str],
) -> (i32, String, String) {
    let mut runner = staged_runner(harness, verify_files, verify_intended, verify_from);
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    runner.clean_files = runner
        .apply_files
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    runner.clean_from = 1;
    let inv = umbrella_invocation(harness, words);
    harness.execute_with(&inv, &runner)
}

fn merged_runs(harness: &Harness) -> Vec<Value> {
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

#[test]
fn check_rejects_build_output_and_names_the_file() {
    let harness = Harness::umbrella_clean("umbrella-check-build-output");
    let git = |args: &[&str]| {
        drop(
            dx_process_core::capture::run_checked(
                dx_process_core::capture::git(&harness.workspace).args(args),
                DEFAULT_TIMEOUT,
            )
            .unwrap_or_else(|error| panic!("{error}")),
        );
    };
    git(&["init", "-q"]);
    harness.write_source("cli/target/debug/dx", "binary");
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("cli/target/debug/dx"), "{out}{err}");
    assert!(!out.contains("Running format"), "{out}");
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

fn dirty_build_output(name: &str) -> Harness {
    let harness = Harness::umbrella_clean(name);
    drop(
        dx_process_core::capture::run_checked(
            dx_process_core::capture::git(&harness.workspace).args(["init", "-q"]),
            DEFAULT_TIMEOUT,
        )
        .unwrap_or_else(|error| panic!("{error}")),
    );
    harness.write_source("cli/target/debug/dx", "binary");
    harness
}

#[test]
fn lint_check_rejects_build_output_without_launching_bazel() {
    let harness = dirty_build_output("umbrella-lint-build-output");
    let (code, out, err) = harness.run(&["lint", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("cli/target/debug/dx"), "{out}{err}");
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

#[test]
fn lint_json_names_build_output_in_change() {
    let harness = dirty_build_output("umbrella-lint-json-build-output");
    let (code, out, err) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        json_events(&out)
            .iter()
            .any(|event| event["code"] == "build_output_in_change"),
        "{out}"
    );
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

#[test]
fn lint_apply_is_not_refused_for_build_output() {
    let harness = dirty_build_output("umbrella-lint-apply-build-output");
    let (_, out, err) = harness.run(&["lint", "--apply", "--output=text"]);
    assert!(!err.contains("build output in change"), "{out}{err}");
    assert!(!out.contains("build output in change"), "{out}{err}");
}

#[test]
fn check_json_reports_build_output_before_finishing() {
    let harness = dirty_build_output("umbrella-check-json-build-output");
    let (code, out, err) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let error = events
        .iter()
        .position(|event| event["code"] == "build_output_in_change")
        .unwrap_or_else(|| panic!("{out}"));
    let last = events.len() - 1;
    assert!(error < last, "{out}");
    assert_eq!(events[last]["event"], "command_finished");
    assert_eq!(events[last]["exit_code"], 1i32);
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

#[test]
fn check_ignores_source_named_target_committed_on_main() {
    let harness = Harness::umbrella_clean("umbrella-check-source-target");
    let root = harness.workspace.clone();
    let git = |args: &[&str]| {
        drop(dx_test_scratch::git(&root, &root, args).unwrap());
    };
    git(&["init", "-q", "-b", "main"]);
    harness.write_source("src/x/target/Foo.java", "class Foo {}");
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "init"]);
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("Running format analysis"), "{out}");
}

#[test]
fn check_reports_a_git_failure_from_the_build_output_check() {
    let harness = Harness::umbrella_clean("umbrella-check-git-failed");
    let git = |args: &[&str]| {
        drop(
            dx_process_core::capture::run_checked(
                dx_process_core::capture::git(&harness.workspace).args(args),
                DEFAULT_TIMEOUT,
            )
            .unwrap_or_else(|error| panic!("{error}")),
        );
    };
    git(&["init", "-q"]);
    fs::write(harness.workspace.join(".git/index"), b"garbage").expect("index");
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 2i32, "{out}{err}");
    assert!(err.contains("build-output check failed"), "{out}{err}");
    assert_eq!(harness.seen_env.borrow().len(), 0);
}

#[test]
fn check_clean_runs_every_phase_in_order() {
    let harness = Harness::umbrella_clean("umbrella-check-clean");
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let phases = ["generate", "format", "lint", "typecheck"];
    let positions: Vec<usize> = phases
        .iter()
        .map(|phase| {
            out.find(&format!("Running {phase} "))
                .unwrap_or_else(|| panic!("{phase} did not report: {out}"))
        })
        .collect();
    assert!(positions.is_sorted(), "{out}");
    assert_eq!(
        err.matches("no findings").count(),
        phases.len() - 1,
        "each analysis phase reports its result: {err}"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        2,
        "generate and one quality build shared by the other phases"
    );
}

#[test]
fn check_json_counts_the_shared_quality_build_once() {
    let mut harness = Harness::umbrella_clean("umbrella-check-actions");
    harness.build_metrics = Some(build_metrics_line(10, 9, 2, 3, 5));
    let (code, out, err) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let phases: Vec<&Value> = events
        .iter()
        .filter(|event| event["event"] == "phase_finished" && event.get("actions").is_some())
        .collect();
    assert_eq!(phases.len(), 1, "{out}");
    assert_eq!(phases[0]["phase"], "format", "{out}");
    let counts = serde_json::json!({"created": 10i32, "executed": 4i32, "cache_hits": {"disk": 2i32, "remote": 3i32, "local": 5i32}, "processes": {"total": 9i32, "by_kind": {"disk cache hit": 2i32, "linux-sandbox": 4i32, "remote cache hit": 3i32}}});
    assert_eq!(phases[0]["actions"], counts, "{out}");
    assert_eq!(finished_actions(&out), Some(counts));
}

fn bes_harness(name: &str) -> Harness {
    let mut harness = Harness::umbrella_clean(name);
    harness.build_metrics = Some(format!(
        "{BES_EVENTS}\n{}",
        build_metrics_line(10, 9, 2, 3, 5)
    ));
    harness
}

fn without_phase_noise(err: &str) -> String {
    err.lines()
        .filter(|line| *line != "no findings in 1 target(s)" && !line.starts_with("dx: phase "))
        .flat_map(|line| [line, "\n"])
        .collect()
}

#[test]
fn check_text_prints_the_bes_url_once_and_a_line_per_phase() {
    let harness = bes_harness("umbrella-check-phase-lines");
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        err.matches("dx: BES results: https://app.example.com/invocation/inv-42\n")
            .count(),
        1,
        "{err}"
    );
    assert!(!err.contains("hunter2"), "{err}");
    let lines: Vec<&str> = err
        .lines()
        .filter(|line| line.starts_with("dx: phase "))
        .collect();
    let labels: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.strip_prefix("dx: phase ")?.split(':').next())
        .collect();
    assert_eq!(labels, ["generate", "format", "lint", "typecheck"], "{err}");
    let format = lines
        .iter()
        .find(|line| line.contains("phase format"))
        .expect("format");
    assert_eq!(
        format.split_once(", ").map(|(_, processes)| processes),
        Some("9 processes: 2 disk cache hit, 3 remote cache hit, 4 linux-sandbox"),
        "{err}"
    );
    let url = err.find("dx: BES results:").expect("url");
    assert!(url < err.find("dx: phase format").expect("format"), "{err}");
}

#[test]
fn check_quiet_hides_the_phase_lines_and_the_bes_url() {
    let harness = bes_harness("umbrella-check-phase-quiet");
    let (code, out, err) = harness.run(&["check", "--output=text", "--quiet"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("dx: phase "), "{err}");
    assert!(!err.contains("BES results"), "{err}");
}

#[test]
fn check_without_bes_prints_no_url() {
    let harness = Harness::umbrella_clean("umbrella-check-no-bes");
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("BES results"), "{err}");
    assert!(err.contains("dx: phase generate: "), "{err}");
}

#[test]
fn check_json_carries_the_bes_url_and_phase_times() {
    let harness = bes_harness("umbrella-check-phase-json");
    let (code, out, err) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("dx: phase "), "{err}");
    let events = json_events(&out);
    let finished = events.last().expect("last");
    assert_eq!(
        finished["bes_url"], "https://app.example.com/invocation/inv-42",
        "{out}"
    );
    let phases = finished["phases"].as_array().expect("phases");
    let names: Vec<&str> = phases
        .iter()
        .filter_map(|entry| entry["phase"].as_str())
        .collect();
    assert_eq!(names, ["generate", "format", "lint", "typecheck"], "{out}");
    assert!(
        phases.iter().all(|phase| phase["wall_ms"].is_u64()),
        "{out}"
    );
    assert_eq!(phases[1]["processes"]["total"], 9i32, "{out}");
}

#[test]
fn check_json_brackets_phase_lifecycles() {
    let harness = Harness::umbrella_clean("umbrella-check-json");
    let (code, out, err) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(events.first().expect("first")["event"], "command_started");
    assert_eq!(events.first().expect("first")["command"], "check");
    assert_eq!(events.last().expect("last")["event"], "command_finished");
    assert_eq!(events.last().expect("last")["exit_code"], 0i32);
    assert_eq!(
        events.last().expect("last")["results_complete"],
        serde_json::json!(true),
        "{out}"
    );
    assert!(
        events_of_kind(&events, "notice")
            .iter()
            .all(|notice| notice["code"] != "umbrella_phase_skipped"),
        "{out}"
    );
    assert_eq!(events_of_kind(&events, "command_started").len(), 1);
    assert_eq!(events_of_kind(&events, "command_finished").len(), 1);
    let boundaries: Vec<(&str, &str)> = events
        .iter()
        .filter(|event| event["event"] == "phase_started" || event["event"] == "phase_finished")
        .map(|event| {
            (
                event["event"].as_str().expect("event"),
                event["phase"].as_str().expect("phase"),
            )
        })
        .collect();
    assert_eq!(
        boundaries,
        vec![
            ("phase_started", "generate"),
            ("phase_finished", "generate"),
            ("phase_started", "format"),
            ("phase_finished", "format"),
            ("phase_started", "lint"),
            ("phase_finished", "lint"),
            ("phase_started", "typecheck"),
            ("phase_finished", "typecheck"),
        ]
    );
    for event in &events[1..events.len() - 1] {
        assert_eq!(event["command"], "check", "{event}");
        let phase = event["phase"].as_str().expect("phase");
        assert_eq!(
            event["correlation"],
            serde_json::json!(format!("check/{phase}")),
            "{event}"
        );
        assert_eq!(event["schema"]["major"], 4i32, "{event}");
    }
}

fn generate_failed_harness(name: &str) -> Harness {
    let mut harness = Harness::umbrella_findings(name);
    harness.bazel_code = 1i32;
    harness.intended = Some(intended_witness_failed(
        "check",
        r#"{"language":"cc","message":"boom"}"#,
    ));
    harness
}

#[test]
fn check_stops_after_generate_failure() {
    let harness = generate_failed_harness("umbrella-generate-failed");
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains(
            "dx: phases: generate failed, format skipped, lint skipped, typecheck skipped"
        ),
        "{err}"
    );
    assert_eq!(harness.seen_env.borrow().len(), 1, "only generate launches");
}

#[test]
fn check_json_marks_phases_skipped_after_generate_failure() {
    let harness = generate_failed_harness("umbrella-generate-failed-json");
    let (code, out, _) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let skipped = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_skipped")
        .count();
    assert_eq!(skipped, 3, "{out}");
}

#[test]
fn check_runs_every_phase_after_ordinary_findings() {
    let harness = Harness::umbrella_findings("umbrella-continue");
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(out.contains("Running format analysis for //..."), "{out}");
    assert!(out.contains("Running lint analysis for //..."), "{out}");
    assert!(
        out.contains("Running typecheck analysis for //..."),
        "{out}"
    );
    assert!(out.contains("Running generate for //..."), "{out}");
    assert!(
        err.contains(
            "dx: phases: generate failed, format findings, lint findings, typecheck findings"
        ),
        "{err}"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n",
        "check mode never mutates"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        2,
        "generate and the shared build"
    );
}

#[test]
fn check_json_reports_every_phase_after_findings() {
    let harness = Harness::umbrella_findings("umbrella-continue-json");
    let (code, out, _) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    assert_eq!(events.first().expect("first")["command"], "check");
    assert_eq!(events.last().expect("last")["event"], "command_finished");
    assert_eq!(events.last().expect("last")["exit_code"], 1i32);
    assert_eq!(events_of_kind(&events, "command_started").len(), 1);
    assert_eq!(events_of_kind(&events, "command_finished").len(), 1);
    let started: Vec<&str> = events_of_kind(&events, "phase_started")
        .iter()
        .map(|event| event["phase"].as_str().expect("phase"))
        .collect();
    assert_eq!(started, vec!["generate", "format", "lint", "typecheck"]);
    let format_finished = events_of_kind(&events, "phase_finished")
        .into_iter()
        .find(|event| event["phase"] == "format")
        .expect("format finished");
    assert_eq!(format_finished["exit_code"], 1i32);
    assert_eq!(format_finished["correlation"], "check/format");
    let findings: Vec<&str> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_findings")
        .map(|notice| notice["correlation"].as_str().expect("correlation"))
        .collect();
    assert_eq!(
        findings,
        vec!["check/format", "check/lint", "check/typecheck"]
    );
}

#[test]
fn fix_applies_generate_mutation_after_clean_quality() {
    let mut harness = Harness::new("umbrella-fix");
    harness.write_source("src/a.py", "x = 1\n");
    harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", "xyz\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    harness.intended = Some(intended_witness(
        "default",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    let staged = harness.staged_artifacts();
    let (code, out, err) = fix_apply_with_staged_verify(
        &harness,
        staged,
        Some(intended_witness("check", true, "", "")),
        4,
        &["check", "--apply", "--output=text"],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("Modified rust/tests/fixtures/hello/BUILD.bazel"),
        "{out}"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    assert_eq!(
        out.matches("Running generate").count(),
        1,
        "only quality writes rerun generate: {out}"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        5,
        "four apply launches plus one verification launch of generate"
    );
}

#[test]
fn fix_apply_verifies_quality_apply_with_clean_recheck() {
    let mut harness = Harness::new("umbrella-fix-verify");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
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
        5,
        &["check", "--apply", "--output=text"],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "the apply pass wrote the validated edit"
    );
    assert!(out.contains("Applied 1 file(s)."), "{out}");
    assert!(
        !err.contains("Not applied"),
        "later phases see the written file and offer no edit: {err}"
    );
    assert_eq!(
        out.matches("Running format analysis for //...").count(),
        1,
        "a clean verification stays silent: {out}"
    );
    assert_eq!(
        out.matches("Running generate").count(),
        2,
        "format wrote a file, so generate runs again after typecheck: {out}"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        7,
        "five apply launches plus generate and format verification"
    );
}

#[test]
fn check_apply_workspace_config_scope_keeps_the_write_limit() {
    let mut harness = Harness::new("umbrella-config-scope-apply");
    harness.write_source(
        ".bazelrc",
        "build --@rules_rust//rust/settings:clippy.toml=//tools/workspace:clippy.toml\n",
    );
    harness.write_source("tools/workspace/BUILD.bazel", "");
    harness.write_source("tools/workspace/clippy.toml", "");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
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
        5,
        &[
            "check",
            "--apply",
            "tools/workspace/clippy.toml",
            "--output=text",
        ],
    );
    assert!(
        !out.contains("Running format analysis for //..."),
        "{code} {out}{err}"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n",
        "an unrelated file stays unchanged"
    );
    assert!(
        err.matches("next: checked only").count() <= 1,
        "the notice prints once per command: {err}"
    );
    assert!(!out.contains("Applied 1 file(s)."), "{out}");
}

#[test]
fn fix_apply_clean_runs_no_verification() {
    let mut harness = Harness::umbrella_clean("umbrella-fix-clean-no-verify");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["check", "--apply", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        out.matches("Running format analysis for //...").count(),
        1,
        "{out}"
    );
    assert_eq!(out.matches("Running generate").count(), 1, "{out}");
    assert_eq!(
        harness.seen_env.borrow().len(),
        4,
        "four apply launches and no verification"
    );
}

#[test]
fn fix_apply_json_clean_emits_no_verify_events() {
    let mut harness = Harness::umbrella_clean("umbrella-fix-clean-no-verify-json");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["check", "--apply", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert!(
        events.iter().all(|event| !event["correlation"]
            .as_str()
            .is_some_and(|correlation| correlation.starts_with("verify/"))),
        "{out}"
    );
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(0i32)
    );
    assert_eq!(harness.seen_env.borrow().len(), 4);
}

#[test]
fn check_apply_unsafe_reaches_the_quality_phases() {
    let mut harness = Harness::umbrella_clean("umbrella-unsafe");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["check", "--apply", "--unsafe", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        json_events(&out)[0]["unsafe_fixes"],
        serde_json::json!(true)
    );
    let builds = harness.build_argv.borrow();
    let unsafe_builds: Vec<&Vec<String>> = builds
        .iter()
        .filter(|argv| {
            argv.iter()
                .any(|arg| arg == "--aspects_parameters=unsafe_fixes=true")
        })
        .collect();
    assert_eq!(unsafe_builds.len(), 3, "{builds:?}");
    assert!(
        unsafe_builds
            .iter()
            .all(|argv| argv.iter().any(|arg| arg.starts_with("--aspects=")))
    );
}

#[test]
fn whole_repo_check_discards_the_analysis_state_between_phases() {
    let discards = |argv: &[String]| {
        [
            "--notrack_incremental_state",
            "--nokeep_state_after_build",
            "--discard_analysis_cache",
        ]
        .iter()
        .map(|flag| argv.iter().any(|arg| arg == flag))
        .collect::<Vec<bool>>()
    };
    let mut whole = Harness::umbrella_clean("umbrella-whole-repo-discard");
    whole.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = whole.run(&["check", "--apply", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let builds = whole.build_argv.borrow();
    assert_eq!(builds.len(), 4, "{builds:?}");
    for argv in builds.iter() {
        assert_eq!(discards(argv), [true, true, true], "{argv:?}");
    }
    let scoped = Harness::umbrella_findings("umbrella-scoped-keeps-analysis");
    let (_, out_2, err_2) = scoped.run(&["check", "//test:corpus", "--output=text"]);
    let scoped_builds = scoped.build_argv.borrow();
    assert!(!scoped_builds.is_empty(), "{out_2}{err_2}");
    for argv in scoped_builds.iter() {
        assert_eq!(discards(argv), [false, false, false], "{argv:?}");
    }
}

#[test]
fn fix_apply_fails_when_verification_finds_drift() {
    let mut harness = Harness::new("umbrella-fix-verify-fails");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let drift = harness.valid_result(
        vec![Harness::diagnostic("unused", true)],
        vec![harness.replacement(b"y")],
    );
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), drift.clone())
        })
        .collect();
    let (code, out, err) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &["check", "--apply", "--output=text"],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "only the apply pass writes; verification never does"
    );
    assert!(
        err.contains("dx: verification_failed: format failed verification after apply"),
        "{err}"
    );
    assert!(
        !err.contains("verification skipped"),
        "lint and typecheck touched nothing, so none is left to skip: {err}"
    );
    assert_eq!(
        out.matches("Running format analysis for //...").count(),
        2,
        "apply ran format, then verification re-ran it: {out}"
    );
    assert_eq!(
        out.matches("Running lint analysis for //...").count(),
        1,
        "verification stops after the first failing phase: {out}"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        7,
        "five apply launches plus generate and format verification"
    );
}

#[test]
fn fix_apply_json_reports_verification_failure() {
    let mut harness = Harness::new("umbrella-fix-verify-json");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let drift = harness.valid_result(
        vec![Harness::diagnostic("unused", true)],
        vec![harness.replacement(b"y")],
    );
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), drift.clone())
        })
        .collect();
    let (code, out, _) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &["check", "--apply", "--output=json"],
    );
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    assert_eq!(events.first().expect("first")["command"], "check");
    assert_eq!(events.first().expect("first")["mode"], "default");
    let failure = event(&events, "error");
    assert_eq!(failure["code"], serde_json::json!("verification_failed"));
    assert_eq!(failure["phase"], serde_json::json!("format"));
    assert_eq!(failure["correlation"], serde_json::json!("check/format"));
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(1i32)
    );
}

#[test]
fn verification_failure_names_the_skipped_phases() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    announce_verification_failure(
        &mut out,
        &mut err,
        OutputMode::Json,
        "check",
        "format",
        &["lint", "typecheck"],
    )
    .expect("announced");
    let err_8 = String::from_utf8(err).expect("stderr");
    assert!(
        err_8.contains("dx: verification_failed: format failed verification after apply"),
        "{err_8}"
    );
    assert!(
        err_8.contains("verification skipped for lint, typecheck"),
        "{err_8}"
    );
    let events = json_events(&String::from_utf8(out).expect("stdout"));
    assert_eq!(events[0]["code"], serde_json::json!("verification_failed"));
    assert_eq!(events[0]["phase"], serde_json::json!("format"));
}

#[test]
fn verification_collection_failure_is_shown_without_a_failed_phase() {
    let mut verification = Verification {
        failed_phase: None,
        skipped: vec![],
        apply_failed: vec![],
        verified: vec![],
        out: vec![],
        err: vec![],
        readable: true,
        ended: None,
    };
    let forwarded = forward_phase(
        &mut verification.out,
        &mut verification.err,
        OutputMode::Json,
        ("check", "check"),
        "verify/lint",
        (b"not an event\n", b""),
        0,
    );
    assert_eq!(forwarded, Ok(false));
    verification.readable = false;
    let (mut out, mut err) = (Vec::new(), Vec::new());
    deliver_verification(&mut out, &mut err, OutputMode::Json, "check", &verification)
        .expect("delivered");
    let err_7 = String::from_utf8(err).expect("utf8");
    assert!(
        err_7.contains("dx: collection_failed: verify/lint wrote an unreadable event"),
        "{err_7}"
    );
    let out_6 = String::from_utf8(out).expect("utf8");
    let events = json_events(&out_6);
    let failures: Vec<_> = events
        .iter()
        .filter(|event| event["event"] == "error")
        .collect();
    assert_eq!(failures.len(), 1, "{out_6}");
    assert_eq!(failures[0]["code"], serde_json::json!("collection_failed"));
    assert_eq!(
        failures[0]["correlation"],
        serde_json::json!("check/verify/lint")
    );
    assert!(!out_6.contains("verification_failed"), "{out_6}");
}

#[test]
fn clean_verification_delivers_nothing() {
    let verification = Verification {
        failed_phase: None,
        skipped: vec![],
        apply_failed: vec![],
        verified: vec![],
        out: b"buffered out\n".to_vec(),
        err: b"buffered err\n".to_vec(),
        readable: true,
        ended: None,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    deliver_verification(&mut out, &mut err, OutputMode::Json, "check", &verification)
        .expect("delivered");
    assert!(out.is_empty() && err.is_empty());
}

fn oscillating(harness: &Harness) -> Vec<u8> {
    let mut result = quality_result::decode_validated(&harness.valid_result(vec![], vec![]))
        .expect("valid result");
    result.convergence = Convergence::Oscillation as i32;
    result.completed_rounds = 2;
    quality_result::encode_validated(&result).expect("encode")
}

#[test]
fn check_and_fix_keep_going_after_a_diagnostic_free_unstable_phase() {
    for (words, launches) in [(["check", "--output=text"], 2), (["check", "--apply"], 4)] {
        let mut harness = Harness::new("umbrella-unstable");
        harness.write_source("src/a.py", "x = 1\n");
        let bytes = oscillating(&harness);
        drop(harness.results.insert("//test:corpus".to_owned(), bytes));
        let (code, out, err) = harness.run(&words);
        assert_eq!(code, 1i32, "{words:?}: {out}{err}");
        assert!(err.contains(NOT_CONVERGED), "{words:?}: {err}");
        assert!(out.contains("Running lint analysis"), "{words:?}: {out}");
        assert!(out.contains("Running generate"), "{words:?}: {out}");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"x = 1\n",
            "{words:?} keeps the source bytes"
        );
        assert_eq!(harness.seen_env.borrow().len(), launches, "{words:?}");
    }
}

#[test]
fn check_json_forwards_the_unstable_producer() {
    let mut harness = Harness::new("umbrella-unstable-json");
    harness.write_source("src/a.py", "x = 1\n");
    let bytes = oscillating(&harness);
    drop(harness.results.insert("//test:corpus".to_owned(), bytes));
    let (code, out, _) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let failure = events
        .iter()
        .find(|event| event["event"] == "error" && event["correlation"] != "check/generate")
        .expect("error event");
    assert_eq!(failure["code"], "not_converged");
    assert_eq!(
        failure["message"],
        "//test:corpus did not converge: OSCILLATION after 2 round(s) of lint-tool"
    );
    assert_eq!(events.last().expect("last")["exit_code"], 1i32);
}

#[test]
fn fix_apply_verification_fails_on_an_unstable_recheck() {
    let mut harness = Harness::new("umbrella-fix-verify-unstable");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let unstable =
        quality_result::decode_validated(&Harness::result_full(vec![], vec![], vec![], vec![]))
            .map(|mut result| {
                result.convergence = Convergence::Oscillation as i32;
                result.completed_rounds = 2;
                quality_result::encode_validated(&result).expect("encode")
            })
            .expect("valid result");
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), unstable.clone())
        })
        .collect();
    let (code, out, err) = fix_apply_format_edit_then_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &["check", "--apply", "--output=text"],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "the stable apply pass wrote its edit"
    );
    assert!(err.contains(NOT_CONVERGED), "{err}");
    assert!(
        err.contains("dx: verification_failed: format failed verification after apply"),
        "{err}"
    );
    assert!(
        !err.contains("verification skipped"),
        "lint and typecheck touched nothing, so none is left to skip: {err}"
    );
}

#[test]
fn fix_keeps_going_when_a_later_phase_goes_stale() {
    let harness = Harness::umbrella_findings("umbrella-stale");
    let (code, out, _) = harness.run(&["check", "--apply", "--output=text"]);
    assert_eq!(code, 1i32, "{out}");
    assert!(out.contains("Running format analysis for //..."), "{out}");
    assert!(out.contains("Running lint analysis for //..."), "{out}");
    assert!(out.contains("Running typecheck analysis"), "{out}");
    assert!(out.contains("Running generate"), "{out}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "format applied before lint went stale"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        5,
        "every phase launches once, then format is re-checked; stale lint is not"
    );
    assert!(
        harness.seen_env.borrow().iter().flatten().any(|entry| {
            let key = &entry.0;
            key == GENERATE_ENV_INTENDED
        }),
        "generate dispatch ran"
    );
}

fn refused_format(name: &str) -> Harness {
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

#[test]
fn fix_apply_fails_when_format_refuses_a_stale_source() {
    let harness = refused_format("umbrella-fix-refused");
    let (code, out, err) = harness.run(&["check", "--apply", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"z = 2\n"
    );
    assert!(
        err.contains("Not applied: src/a.py (stale_source)"),
        "{err}"
    );
    assert!(out.contains("Running lint analysis for //..."), "{out}");
    assert!(out.contains("Running typecheck analysis"), "{out}");
    assert!(out.contains("Running generate"), "{out}");
    assert_eq!(
        harness.seen_env.borrow().len(),
        5,
        "every phase launches once, then generate is re-checked; the refused format is not"
    );

    let harness_10 = refused_format("umbrella-fix-refused-json");
    let (code_8, out_5, err_6) = harness_10.run(&["check", "--apply", "--output=json"]);
    assert_eq!(code_8, 1i32, "{out_5}{err_6}");
    let events = json_events(&out_5);
    let format_finished = events_of_kind(&events, "phase_finished")
        .into_iter()
        .find(|event| event["phase"] == "format")
        .expect("format finished");
    assert_eq!(format_finished["exit_code"], 1i32, "{out_5}");
    assert_eq!(
        format_finished["changes"]["refused"],
        serde_json::json!(1i32),
        "{out_5}"
    );
    assert!(
        events.iter().all(|event| !event["correlation"]
            .as_str()
            .is_some_and(|correlation| correlation.starts_with("verify/"))),
        "{out_5}"
    );
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(1i32)
    );
    assert_eq!(harness_10.seen_env.borrow().len(), 5);
}

#[test]
fn fix_runs_every_phase_after_a_tool_failure() {
    let harness = Harness::umbrella_clean("umbrella-fix-tool-failure");
    let runner = fail_shared_build_under(&harness, FORMAT_ASPECT, 1);
    let inv = umbrella_invocation(&harness, &["check", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        runner.launches.get(),
        2,
        "generate and the build every quality phase reads"
    );
    let events = json_events(&out);
    let started: Vec<&str> = events_of_kind(&events, "phase_started")
        .iter()
        .map(|event| event["phase"].as_str().expect("phase"))
        .collect();
    assert_eq!(started, vec!["generate", "format", "lint", "typecheck"]);
    let failures: Vec<&str> = events_of_kind(&events, "error")
        .iter()
        .map(|event| event["correlation"].as_str().expect("correlation"))
        .collect();
    assert_eq!(failures, vec!["check/format"], "{out}");
    assert!(
        events_of_kind(&events, "notice")
            .iter()
            .all(|notice| notice["code"] != "umbrella_phase_skipped"),
        "{out}"
    );
    let finished = *events_of_kind(&events, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
}

fn fix_apply_lint_fails(
    harness: &Harness,
    verify_result: &[u8],
    output: &str,
) -> (i32, String, String) {
    let mut staged = staged_runner(
        harness,
        harness
            .staged_artifacts()
            .iter()
            .map(|entry| {
                let path = &entry.0;
                (path.clone(), verify_result.to_vec())
            })
            .collect(),
        Some(intended_witness("check", true, "", "")),
        5,
    );
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    staged.clean_files = staged
        .apply_files
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    staged.clean_from = 1;
    let runner = FailFrom {
        code: 7,
        from: 2,
        inner: staged,
        launches: Cell::new(0),
        to: Some(3),
    };
    let output_flag = format!("--output={output}");
    let inv = umbrella_invocation(harness, &["check", "--apply", output_flag.as_str()]);
    harness.execute_with(&inv, &runner)
}

fn partial_failure_harness(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness
}

#[test]
fn fix_apply_partial_failure_rechecks_passing_phases() {
    let harness = partial_failure_harness("umbrella-fix-partial-recheck");
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let (code, out, err) = fix_apply_lint_fails(&harness, &clean, "json");
    let events = json_events(&out);
    let lint_code = events
        .iter()
        .find(|event| event["event"] == "phase_finished" && event["phase"] == "lint")
        .expect("lint finished")["exit_code"]
        .as_i64()
        .expect("lint code");
    assert_ne!(lint_code, 0, "{out}");
    assert_eq!(i64::from(code), lint_code, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "format applied before lint failed"
    );
    let verify: Vec<&str> = events
        .iter()
        .filter_map(|event| event["correlation"].as_str())
        .filter(|correlation| correlation.starts_with("check/verify/"))
        .collect();
    assert!(verify.contains(&"check/verify/format"), "{out}{err}");
    assert!(!verify.contains(&"check/verify/lint"), "{out}");
    assert!(
        err.contains("verification passed after apply for generate, format")
            && err.contains("failed during apply: lint"),
        "{err}"
    );
    assert_eq!(
        events_of_kind(&events, "command_finished").len(),
        1,
        "{out}"
    );
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(lint_code)
    );
}

#[test]
fn fix_apply_partial_failure_reports_a_failing_recheck() {
    let harness = partial_failure_harness("umbrella-fix-partial-recheck-fails");
    let unstable =
        quality_result::decode_validated(&Harness::result_full(vec![], vec![], vec![], vec![]))
            .map(|mut result| {
                result.convergence = Convergence::Oscillation as i32;
                result.completed_rounds = 2;
                quality_result::encode_validated(&result).expect("encode")
            })
            .expect("valid result");
    let (code, out, err) = fix_apply_lint_fails(&harness, &unstable, "text");
    assert_eq!(code, 7i32, "the failed phase's code stays: {out}{err}");
    assert!(
        err.contains("dx: verification_failed: format failed verification after apply"),
        "{err}"
    );
}

#[test]
fn fix_apply_does_not_recheck_the_failed_phase() {
    let mut harness = Harness::new("umbrella-fix-failed-no-verify");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = staged_runner(
        &harness,
        harness.staged_artifacts(),
        Some(intended_witness("check", true, "", "")),
        5,
    );
    let runner = FailFrom {
        code: 1,
        from: 3,
        inner: staged,
        launches: Cell::new(0),
        to: Some(4),
    };
    let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n",
        "format applied before typecheck failed"
    );
    assert_eq!(
        runner.launches.get(),
        7,
        "five phase launches plus the generate and format rechecks, never the failed typecheck"
    );
    let events = json_events(&out);
    assert!(
        events.iter().all(|event| event["correlation"]
            .as_str()
            .is_none_or(|correlation| correlation != "verify/typecheck")),
        "{out}"
    );
    assert_eq!(
        events.last().expect("last")["exit_code"],
        serde_json::json!(1i32)
    );
}

#[test]
fn check_runs_every_phase_after_a_tool_failure() {
    let harness = Harness::umbrella_clean("umbrella-check-tool-failure");
    let runner = fail_shared_build_under(&harness, LINT_ASPECT, 1);
    let inv = umbrella_invocation(&harness, &["check", "--output=text"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        out.contains("Running typecheck analysis for //..."),
        "{out}"
    );
    assert!(out.contains("Running generate for //..."), "{out}");
    assert!(
        err.contains("dx: analysis_failed: lint analysis failed"),
        "{err}"
    );
    assert!(
        err.contains("dx: phases: generate clean, format clean, lint failed, typecheck clean"),
        "{err}"
    );
    assert_eq!(
        runner.launches.get(),
        2,
        "generate and the build every quality phase reads"
    );
}

#[test]
fn check_runs_every_phase_after_a_lint_compile_error() {
    let harness = Harness::umbrella_clean("umbrella-check-compile");
    let mut runner = compile_fail_at_lint(&harness);
    runner.at = 1;
    runner.bep_line = format!(
        "{}\n{}",
        runner.bep_line,
        failed_target("//app:bin", LINT_ASPECT)
    );
    let inv = umbrella_invocation(&harness, &["check", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        runner.launches.get(),
        2,
        "generate and the build every quality phase reads"
    );
    let events = json_events(&out);
    assert!(
        events_of_kind(&events, "notice")
            .iter()
            .all(|notice| notice["code"] != "umbrella_phase_skipped"),
        "{out}"
    );
    let errors = events_of_kind(&events, "error");
    assert!(
        errors.iter().any(|event| event["code"] == "bazel_failed"
            && event["cause"] == "bazel"
            && event["correlation"] == "check/lint"),
        "{out}"
    );
    assert!(!out.contains("analysis_failed"), "{out}");
    let failures = events_of_kind(&events, "build_failure");
    assert_eq!(failures.len(), 1, "{out}");
    assert_eq!(failures[0]["correlation"], "check/lint");
    assert_eq!(
        failures[0]["diagnostics"]["items"][0]["path"],
        "app/src/main.rs"
    );
    assert_eq!(events.last().expect("last")["exit_code"], 1i32, "{out}");
}

#[test]
fn fix_stops_after_a_lint_compile_error() {
    let harness = Harness::umbrella_clean("umbrella-fix-compile");
    let runner = compile_fail_at_lint(&harness);
    let inv = umbrella_invocation(&harness, &["check", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(runner.launches.get(), 3, "typecheck never launches");
    let events = json_events(&out);
    let skipped: Vec<&str> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_skipped")
        .filter_map(|notice| notice["message"].as_str())
        .collect();
    assert_eq!(
        skipped,
        vec!["typecheck skipped after lint failed to compile"]
    );
    let errors = events_of_kind(&events, "error");
    assert!(
        errors
            .iter()
            .any(|event| event["code"] == "bazel_failed" && event["correlation"] == "check/lint"),
        "{out}"
    );
}

#[test]
fn a_selection_stop_without_an_error_event_gains_one_before_the_closing_event() {
    let started = br#"{"event":"phase_started","phase":"format"}"#;
    let finished = br#"{"event":"phase_finished","phase":"format","exit_code":2}"#;
    let mut out = [&started[..], b"\n", &finished[..], b"\n"].concat();
    let mut err = b"ERROR: no such target\nINFO: done\n".to_vec();
    explain_selection_stop(OutputMode::Json, "format", 2, (&mut out, &mut err));
    let lines: Vec<Value> = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("event"))
        .collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[1]["event"], "error");
    assert_eq!(lines[1]["code"], "invalid_scope");
    assert_eq!(lines[2]["event"], "phase_finished");
    let message = lines[1]["message"].as_str().expect("message");
    assert!(message.contains("INFO: done"), "{message}");
    assert!(
        message.contains("pass a Bazel label or package"),
        "{message}"
    );
}

#[test]
fn a_selection_stop_that_already_has_an_error_event_is_left_alone() {
    let error = br#"{"event":"error","code":"invalid_arguments","message":"x"}"#;
    let mut out = [&error[..], b"\n"].concat();
    let before = out.clone();
    let mut err = Vec::new();
    explain_selection_stop(OutputMode::Json, "format", 2, (&mut out, &mut err));
    assert_eq!(out, before);
}

#[test]
fn a_silent_text_selection_stop_writes_a_stderr_line() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    explain_selection_stop(
        OutputMode::Text { quiet: false },
        "format",
        2,
        (&mut out, &mut err),
    );
    let text = String::from_utf8(err).expect("utf8");
    assert!(
        text.starts_with("dx: invalid_scope: format rejected"),
        "{text}"
    );
}

#[test]
fn umbrella_stdout_report_is_rejected_pre_exec() {
    let harness = Harness::umbrella_clean("umbrella-stdout-report");
    let (code, _, err) = harness.run(&["check", "--report=sarif=-", "--output=text"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("share one stdout document"), "{err}");
    assert!(harness.seen_env.borrow().is_empty(), "no phase launched");
}

#[test]
fn umbrella_unknown_report_is_rejected_pre_exec() {
    let harness = Harness::umbrella_clean("umbrella-unknown-report");
    let (code, _, err) = harness.run(&["check", "--report=junit=out.xml"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("unsupported report format"), "{err}");
    assert!(harness.seen_env.borrow().is_empty(), "no phase launched");
}

#[test]
fn umbrella_sarif_merges_executed_phases_in_order() {
    let harness = Harness::umbrella_clean("umbrella-sarif");
    let (code, out, err) = harness.run(&["check", "--output=json", "--report=sarif=out.sarif"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let report = *events_of_kind(&events, "report")
        .last()
        .expect("umbrella report");
    assert_eq!(report["format"], serde_json::json!("sarif"));
    assert_eq!(report["path"], serde_json::json!("out.sarif"));
    assert_eq!(
        report["results_complete"],
        serde_json::json!(true),
        "every phase ran and every capture parsed"
    );
    assert_eq!(
        event(&events, "command_finished")["results_complete"],
        serde_json::json!(true)
    );
    let document: Value =
        serde_json::from_slice(&fs::read(harness.workspace.join("out.sarif")).expect("sarif"))
            .expect("SARIF JSON");
    assert_eq!(
        document["runs"].as_array().expect("runs").len(),
        2,
        "lint and typecheck each contribute one run"
    );
    assert_eq!(
        document["runs"][0], document["runs"][1],
        "both phases replay the shared clean fixture"
    );

    let (code_7, out_4, _) = harness.run(&["check", "--output=text", "--report=sarif=out.sarif"]);
    assert_eq!(code_7, 0i32, "{out_4}");
    assert_eq!(
        out_4.lines().last().expect("last line"),
        "Wrote sarif report to out.sarif."
    );
}

#[test]
fn fix_sarif_covers_only_executed_phases() {
    let mut harness = Harness::umbrella_findings("umbrella-sarif-stop");
    harness.free_disk_bytes = Some(1 << 20i32);
    let run = |output: &str| {
        let runner = FailFrom {
            code: 36,
            from: 1,
            inner: harness.runner(),
            launches: Cell::new(0),
            to: None,
        };
        let inv = umbrella_invocation(&harness, &["check", output, "--report=sarif=out.sarif"]);
        harness.execute_with(&inv, &runner)
    };
    let (code, out, err) = run("--output=json");
    assert_eq!(code, 36i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(
        events_of_kind(&events, "report")
            .last()
            .expect("umbrella report")["results_complete"],
        serde_json::json!(false),
        "a run stopped at the shared build leaves the report incomplete"
    );
    let document: Value =
        serde_json::from_slice(&fs::read(harness.workspace.join("out.sarif")).expect("sarif"))
            .expect("SARIF JSON");
    assert_eq!(
        document["runs"].as_array().expect("runs").len(),
        0,
        "no SARIF-capable phase finished, no runs"
    );

    let (code_6, _, err_5) = run("--diff");
    assert_eq!(code_6, 36i32);
    assert!(
        err_5.contains(
            "Wrote sarif report to out.sarif (incomplete: generate failed, \
             format failed, lint skipped, typecheck skipped)."
        ),
        "{err_5}"
    );
    assert!(
        err_5.contains(
            "dx: phases: generate failed, format failed, lint skipped, typecheck skipped"
        ),
        "{err_5}"
    );
}

#[test]
fn umbrella_sarif_skips_phase_that_could_not_render() {
    let harness = Harness::umbrella_findings("umbrella-sarif-unrendered");
    let (code, out, err) = harness.run(&[
        "check",
        "--apply",
        "--output=text",
        "--report=sarif=out.sarif",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("failed to render SARIF report"), "{err}");
    assert!(
        out.contains(
            "Wrote sarif report to out.sarif \
             (incomplete: generate failed, lint failed, typecheck failed)."
        ),
        "{out}"
    );
    let document: Value =
        serde_json::from_slice(&fs::read(harness.workspace.join("out.sarif")).expect("sarif"))
            .expect("SARIF JSON");
    assert!(
        document["runs"].as_array().expect("runs").is_empty(),
        "the phase that never rendered contributes no runs"
    );
}

#[test]
fn umbrella_report_write_failure_fails() {
    let harness = Harness::umbrella_clean("umbrella-report-fail");
    let (code, _, err) = harness.run(&[
        "check",
        "--output=text",
        "--report=sarif=missing-dir/out.sarif",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("report_failed"), "{err}");

    let (code_5, out, _) = harness.run(&[
        "check",
        "--output=json",
        "--report=sarif=missing-dir/out.sarif",
    ]);
    assert_eq!(code_5, 1i32, "{out}");
    assert!(out.contains("\"code\":\"report_failed\""), "{out}");
}

#[test]
fn umbrella_report_into_a_directory_ends_with_one_finished() {
    let harness = Harness::umbrella_clean("umbrella-report-dir");
    fs::create_dir_all(harness.workspace.join("out.sarif")).expect("directory");
    let (code, out, _) = harness.run(&["check", "--output=json", "--report=sarif=out.sarif"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let finished = events
        .iter()
        .filter(|event| event["event"] == "command_finished")
        .count();
    assert_eq!(finished, 1, "{out}");
    assert_eq!(
        events.last().expect("last")["event"],
        "command_finished",
        "{out}"
    );
    assert!(
        events.iter().any(|event| event["code"] == "report_failed"),
        "{out}"
    );
}

#[test]
fn umbrella_failed_phase_and_failed_report_still_fails() {
    let harness = Harness::umbrella_findings("umbrella-report-fail-stop");
    let (code, _, err) = harness.run(&[
        "check",
        "--output=text",
        "--report=sarif=missing-dir/out.sarif",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("report_failed"), "{err}");
}

#[test]
fn fix_json_reports_umbrella_lifecycle() {
    let harness = Harness::umbrella_clean("umbrella-fix-json");
    let (code, out, err) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(events.first().expect("first")["command"], "check");
    assert_eq!(
        events.first().expect("first")["mode"],
        "check",
        "bare fix checks without --apply"
    );
    assert_eq!(events.last().expect("last")["exit_code"], 0i32);
}

#[test]
fn umbrella_diff_renders_every_phase_patch() {
    let harness = Harness::umbrella_findings("umbrella-diff");
    let (code, out, _) = harness.run(&["check", "--diff"]);
    assert_eq!(code, 1i32, "{out}");
    assert!(out.contains("src/a.py"), "{out}");
    assert_eq!(
        harness.seen_env.borrow().len(),
        2,
        "generate and the shared build"
    );
}

#[test]
fn check_json_correlates_one_phase_start_per_phase() {
    let harness = Harness::umbrella_clean("umbrella-phase-events");
    let (code, out, err) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert!(
        events_of_kind(&events, "operation").is_empty(),
        "{:?}",
        events_of_kind(&events, "operation")
    );
    let started = events_of_kind(&events, "phase_started");
    let described: Vec<(&str, &str, &str)> = started
        .iter()
        .map(|event| {
            (
                event["command"].as_str().expect("command"),
                event["phase"].as_str().expect("phase"),
                event["mode"].as_str().expect("mode"),
            )
        })
        .collect();
    assert_eq!(
        described,
        vec![
            ("check", "generate", "check"),
            ("check", "format", "check"),
            ("check", "lint", "check"),
            ("check", "typecheck", "check")
        ]
    );
    for (index, phase) in ["generate", "format", "lint", "typecheck"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            started[index]["correlation"],
            serde_json::json!(format!("check/{phase}")),
            "{phase}"
        );
    }
    assert!(
        events_of_kind(&events, "notice").is_empty(),
        "nothing skipped, nothing to notice"
    );
}

#[test]
fn check_skips_the_later_phases_after_bazel_runs_out_of_memory() {
    let harness = Harness::umbrella_clean("umbrella-out-of-memory");
    let inv = umbrella_invocation(&harness, &["check", "--output=json"]);
    let runner = FailFrom {
        inner: harness.runner(),
        from: 1,
        to: None,
        code: 33,
        launches: Cell::new(0),
    };
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 33i32, "{out}{err}");
    let events = json_events(&out);
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors[0]["code"], serde_json::json!("server_out_of_memory"));
    assert_eq!(errors[0]["cause"], serde_json::json!("host"));
    let skipped = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == serde_json::json!("umbrella_phase_skipped"))
        .count();
    assert!(skipped > 0, "{out}");
}

#[test]
fn check_reports_a_full_disk_once_and_skips_the_later_phases() {
    let mut harness = Harness::umbrella_clean("umbrella-disk-full");
    harness.free_disk_bytes = Some(1 << 20i32);
    let inv = umbrella_invocation(&harness, &["check", "--output=json"]);
    let runner = FailFrom {
        inner: harness.runner(),
        from: 1,
        to: None,
        code: 36,
        launches: Cell::new(0),
    };
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 36i32, "{out}{err}");
    assert!(err.contains("dx: disk_full: "), "{err}");
    assert!(!err.contains("analysis_failed"), "{err}");
    let events = json_events(&out);
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors.len(), 1, "{out}");
    assert_eq!(errors[0]["code"], serde_json::json!("disk_full"));
    assert_eq!(errors[0]["cause"], serde_json::json!("host"));
    assert_eq!(errors[0]["correlation"], serde_json::json!("check/format"));
    let skipped: Vec<&str> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == serde_json::json!("umbrella_phase_skipped"))
        .filter_map(|notice| notice["message"].as_str())
        .collect();
    assert_eq!(
        skipped,
        vec![
            "lint skipped after format failed to run its tools",
            "typecheck skipped after format failed to run its tools"
        ]
    );
}

#[test]
fn check_json_names_every_skipped_phase() {
    let mut harness = Harness::umbrella_clean("umbrella-skip-events");
    harness.free_disk_bytes = Some(1 << 20i32);
    let runner = FailFrom {
        inner: harness.runner(),
        from: 1,
        to: None,
        code: 36,
        launches: Cell::new(0),
    };
    let inv = umbrella_invocation(
        &harness,
        &["check", "--output=json", "--report=sarif=out.sarif"],
    );
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 36i32, "{out}{err}");
    let events = json_events(&out);
    let skipped: Vec<(&str, &str)> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] != "disk_low")
        .map(|notice| {
            (
                notice["code"].as_str().expect("code"),
                notice["message"].as_str().expect("message"),
            )
        })
        .collect();
    assert_eq!(
        skipped,
        vec![
            (
                CODE_UMBRELLA_PHASE_SKIPPED,
                "lint skipped after format failed to run its tools"
            ),
            (
                CODE_UMBRELLA_PHASE_SKIPPED,
                "typecheck skipped after format failed to run its tools"
            )
        ]
    );
    for notice in events_of_kind(&events, "notice")
        .into_iter()
        .filter(|notice| notice["code"] == "umbrella_phase_skipped")
    {
        assert_eq!(notice["related_command"], serde_json::json!("check"));
        assert!(notice["correlation"].is_string(), "{notice}");
    }
    assert_eq!(
        events_of_kind(&events, "report")
            .last()
            .expect("umbrella report")["results_complete"],
        serde_json::json!(false)
    );
    let finished = *events_of_kind(&events, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(36i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
    assert_eq!(
        harness.seen_env.borrow().len(),
        2,
        "unsafe work never starts"
    );
}

#[test]
fn check_missing_capture_fails_the_run_and_keeps_valid_partial_runs() {
    let (harness, code, out, err) = umbrella_with_broken_capture(
        Harness::umbrella_clean("umbrella-missing-capture"),
        Rewrite::Remove,
        &["check", "--output=text", "--report=sarif=out.sarif"],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        without_phase_noise(&err),
        "dx: collection_failed: lint wrote no sarif capture\n",
        "{err}"
    );
    assert_eq!(
        out.lines().last().expect("last line"),
        "Wrote sarif report to out.sarif (incomplete: lint wrote no sarif capture)."
    );
    for phase in ["format", "lint", "typecheck", "generate"] {
        let marker = match phase {
            "generate" => "Running generate for //...",
            _ => &format!("Running {phase} analysis for //..."),
        };
        assert!(out.contains(marker), "{phase} ran: {out}");
    }
    let runs = merged_runs(&harness);
    assert_eq!(
        runs.len(),
        1,
        "the typecheck capture still lands in the merged document"
    );
    assert!(
        !capture_path(&harness, "lint", 2).exists(),
        "the capture is deleted even when it was never written"
    );
}

#[test]
fn check_missing_capture_reports_an_incomplete_json_document() {
    let (harness, code, out, err) = umbrella_with_broken_capture(
        Harness::umbrella_clean("umbrella-missing-capture-json"),
        Rewrite::Remove,
        &["check", "--output=json", "--report=sarif=out.sarif"],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let failure = event(&events, "error");
    assert_eq!(failure["code"], serde_json::json!(CODE_COLLECTION_FAILED));
    assert_eq!(
        failure["message"],
        serde_json::json!("lint wrote no sarif capture")
    );
    assert_eq!(failure["phase"], serde_json::json!("lint"));
    assert_eq!(failure["correlation"], serde_json::json!("check/lint"));
    assert_eq!(
        events_of_kind(&events, "report")
            .last()
            .expect("umbrella report")["results_complete"],
        serde_json::json!(false)
    );
    let finished = *events_of_kind(&events, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
    assert_eq!(merged_runs(&harness).len(), 1, "{out}");
}

#[test]
fn check_unreadable_capture_fails_the_run() {
    let (harness, code, out, err) = umbrella_with_broken_capture(
        Harness::umbrella_clean("umbrella-unreadable-capture"),
        Rewrite::Block,
        &["check", "--output=text", "--report=sarif=out.sarif"],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        without_phase_noise(&err),
        "dx: collection_failed: lint sarif capture is unreadable\n",
        "{err}"
    );
    assert!(
        out.contains("(incomplete: lint sarif capture is unreadable)"),
        "{out}"
    );
    assert_eq!(merged_runs(&harness).len(), 1, "{out}");
}

#[test]
fn fix_apply_mode_shares_the_same_capture_collector() {
    let mut harness = Harness::umbrella_clean("umbrella-fix-missing-capture");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let staged = harness.staged_artifacts();
    let runner = staged_runner(
        &harness,
        staged,
        Some(intended_witness("check", true, "", "")),
        4,
    );
    let capture = capture_path(&harness, "lint", 2);
    let breaking = RewriteCapture {
        inner: runner,
        capture,
        rewrite: Rewrite::Remove,
        done: Cell::new(false),
    };
    let inv = umbrella_invocation(
        &harness,
        &[
            "check",
            "--apply",
            "--output=text",
            "--report=sarif=out.sarif",
        ],
    );
    let (code, out, err) = harness.execute_with(&inv, &breaking);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        without_phase_noise(&err),
        "dx: collection_failed: lint wrote no sarif capture\n",
        "{err}"
    );
    assert!(
        out.contains("Running generate for //..."),
        "apply mode still runs every phase: {out}"
    );
    assert_eq!(
        out.lines().last().expect("last line"),
        "Wrote sarif report to out.sarif (incomplete: lint wrote no sarif capture)."
    );
    assert_eq!(merged_runs(&harness).len(), 1, "{out}");
}

#[test]
fn check_malformed_capture_fails_the_run() {
    for (name, payload) in [
        ("not json at all", &b"{not json"[..]),
        ("an empty document", &b"{}"[..]),
        ("a document without runs", &br#"{"version":"2.1.0"}"#[..]),
        (
            "a document whose runs are not an array",
            &br#"{"version":"2.1.0","runs":{}}"#[..],
        ),
        (
            "a run without a tool",
            &br#"{"version":"2.1.0","runs":[{"nope":1}]}"#[..],
        ),
        (
            "a tool without a driver",
            &br#"{"version":"2.1.0","runs":[{"tool":{}}]}"#[..],
        ),
        (
            "a driver without a name",
            &br#"{"version":"2.1.0","runs":[{"tool":{"driver":{}}}]}"#[..],
        ),
        ("a bare JSON array", &b"[]"[..]),
    ] {
        let (harness, code, out, err) = umbrella_with_broken_capture(
            Harness::umbrella_clean(&format!("umbrella-malformed-{name}")),
            Rewrite::Bytes(payload),
            &["check", "--output=text", "--report=sarif=out.sarif"],
        );
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        assert_eq!(
            without_phase_noise(&err),
            "dx: collection_failed: lint sarif capture is malformed\n",
            "{name}: {err}"
        );
        assert_eq!(merged_runs(&harness).len(), 1, "{name}: {out}");
    }
}

#[test]
fn check_merged_document_is_deterministic() {
    let (harness, code, _, err) = umbrella_with_broken_capture(
        Harness::umbrella_clean("umbrella-deterministic"),
        Rewrite::Bytes(br#"{"version":"2.1.0","runs":[{"nope":1}]}"#),
        &["check", "--output=text", "--report=sarif=out.sarif"],
    );
    assert_eq!(code, 1i32, "{err}");
    let first = fs::read(harness.workspace.join("out.sarif")).expect("first");
    let (code_4, _, err_4) = harness.run(&["check", "--output=text", "--report=sarif=out.sarif"]);
    assert_eq!(code_4, 0i32, "{err_4}");
    let complete = fs::read(harness.workspace.join("out.sarif")).expect("second");
    assert_eq!(merged_runs(&harness).len(), 2);
    assert_ne!(first, complete, "the broken run never reaches the document");
}

#[test]
fn umbrella_broken_pipe_stdout_fails_with_141() {
    let harness = Harness::umbrella_clean("umbrella-broken-pipe");
    let inv = umbrella_invocation(
        &harness,
        &["check", "--output=text", "--report=sarif=out.sarif"],
    );
    let runner = harness.runner();
    let mut out = dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe);
    let mut err = Vec::new();
    assert_eq!(
        harness.run_streams(&inv, &runner, &mut out, &mut err),
        141i32
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        1,
        "a broken phase stream stops the run after the phase that filled it"
    );
    assert!(
        !harness.workspace.join("out.sarif").exists(),
        "no report is announced or written after stdout breaks"
    );
}

#[test]
fn umbrella_stdout_write_failure_is_operational() {
    struct FailAfterOne {
        seen: usize,
    }
    impl Write for FailAfterOne {
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.seen += 1;
            if self.seen == 1 {
                return Ok(buf.len());
            }
            Err(io::Error::other("boom"))
        }
    }

    let harness = Harness::umbrella_clean("umbrella-stdout-failure");
    let inv = umbrella_invocation(&harness, &["check", "--output=json"]);
    let runner = harness.runner();
    let mut out = FailAfterOne { seen: 0 };
    let mut err = Vec::new();
    assert_eq!(
        harness.run_streams(&inv, &runner, &mut out, &mut err),
        1i32,
        "the first event lands, the phase events do not"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        1,
        "no later phase launched after stdout failed"
    );
    assert_eq!(out.seen, 2, "nothing is written after the failed write");
    assert!(
        err.is_empty(),
        "a stdout failure is not a stderr diagnostic"
    );
}

#[test]
fn collector_classifies_every_capture_state() {
    let dir = temp_dir("umbrella-collector");
    let good = dir.path().join("good.sarif");
    let bad = dir.path().join("bad.sarif");
    let missing = dir.path().join("missing.sarif");
    fs::write(
        &good,
        reports::render_sarif(&["lint-tool".to_owned()], &[], &BTreeMap::new(), true)
            .expect("render"),
    )
    .expect("good capture");
    fs::write(&bad, b"{}").expect("bad capture");

    let mut collector = PhaseCollector::default();
    for phase in UMBRELLA_PHASES {
        collector.plan(phase, phase.name());
    }
    collector.record_exit(0, 1, PhaseKind::Tool);
    collector.require_capture(1, good.clone());
    collector.record_exit(1, 0, PhaseKind::Clean);
    collector.require_capture(2, bad.clone());
    collector.record_exit(2, 0, PhaseKind::Clean);
    collector.require_capture(3, missing.clone());
    collector.record_exit(3, 0, PhaseKind::Clean);
    collector.skip_remaining(String::new());
    collector.collect();

    assert_eq!(
        collector.collection_failures(),
        vec![
            ("lint", "sarif capture is malformed"),
            ("typecheck", "wrote no sarif capture"),
        ]
    );
    assert_eq!(
        collector.reasons(),
        vec![
            "generate failed".to_owned(),
            "lint sarif capture is malformed".to_owned(),
            "typecheck wrote no sarif capture".to_owned(),
        ]
    );
    assert!(!collector.complete());
    let document: Value = serde_json::from_str(&collector.document()).expect("JSON");
    assert_eq!(document["runs"].as_array().expect("runs").len(), 1);

    for path in [&good, &bad, &missing] {
        collector.cleanup();
        assert!(!path.exists(), "{path:?} deleted");
    }
}

#[test]
fn collector_merges_a_complete_run_deterministically() {
    let dir = temp_dir("umbrella-collector-complete");
    let captures: Vec<PathBuf> = ["lint", "typecheck"]
        .iter()
        .map(|name| {
            let path = dir.path().join(format!("{name}.sarif"));
            fs::write(
                &path,
                reports::render_sarif(&[format!("{name}-tool")], &[], &BTreeMap::new(), true)
                    .expect("render"),
            )
            .expect("capture");
            path
        })
        .collect();

    let mut collector = PhaseCollector::default();
    for (index, phase) in UMBRELLA_PHASES.iter().enumerate() {
        collector.plan(*phase, phase.name());
        if let Some(path) = index.checked_sub(2).and_then(|at| captures.get(at)) {
            collector.require_capture(index, path.clone());
        }
        collector.record_exit(index, 0, PhaseKind::Clean);
    }
    collector.collect();
    assert!(collector.complete(), "{:?}", collector.reasons());
    assert!(
        collector.collection_failures().is_empty(),
        "{:?}",
        collector.collection_failures()
    );
    assert!(collector.skipped().is_empty(), "{:?}", collector.skipped());
    assert_eq!(collector.reasons(), Vec::<String>::new());
    let document = collector.document();
    assert_eq!(document, collector.document(), "same input, same bytes");
    let parsed: Value = serde_json::from_str(&document).expect("JSON");
    let runs = parsed["runs"].as_array().expect("runs");
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0]["tool"]["driver"]["name"], "lint-tool");
    assert_eq!(runs[1]["tool"]["driver"]["name"], "typecheck-tool");
}

#[test]
fn phase_kind_maps_each_bazel_exit() {
    let cases = [
        (0i32, true, false, PhaseKind::Clean),
        (3i32, true, false, PhaseKind::Findings),
        (3i32, false, false, PhaseKind::Incomplete),
        (1i32, false, false, PhaseKind::Incomplete),
        (1i32, true, false, PhaseKind::Incomplete),
        (2i32, false, false, PhaseKind::Selection),
        (4i32, true, false, PhaseKind::Selection),
        (8i32, false, false, PhaseKind::Cancelled),
        (36i32, false, false, PhaseKind::Tool),
        (36i32, false, true, PhaseKind::Host),
        (33i32, false, false, PhaseKind::Host),
        (141i32, true, false, PhaseKind::Tool),
        (1i32, false, true, PhaseKind::Host),
        (1i32, true, true, PhaseKind::Host),
        (0i32, true, true, PhaseKind::Clean),
    ];
    for (code, complete, host, kind) in cases {
        assert_eq!(
            test_phase_kind(code, complete, host),
            kind,
            "{code} {complete} {host}"
        );
    }
}

#[test]
fn phase_results_complete_follows_kind() {
    let collect = |code: i32, kind: PhaseKind| {
        let mut collector = PhaseCollector::default();
        for phase in UMBRELLA_PHASES {
            collector.plan(phase, phase.name());
        }
        collector.plan(Command::Test, "test");
        for index in 0..UMBRELLA_PHASES.len() {
            collector.record_exit(index, 0, PhaseKind::Clean);
        }
        collector.record_exit(UMBRELLA_PHASES.len(), code, kind);
        collector.skip_remaining(String::new());
        collector.collect();
        collector
    };
    let findings = collect(3i32, PhaseKind::Findings);
    assert!(findings.complete(), "{:?}", findings.reasons());
    assert!(findings.reasons().is_empty(), "{:?}", findings.reasons());
    assert_eq!(findings.with_findings(), vec!["test"]);
    for code in [1i32, 3i32] {
        let incomplete = collect(code, PhaseKind::Incomplete);
        assert!(!incomplete.complete());
        assert_eq!(incomplete.reasons(), vec!["test failed".to_owned()]);
        assert!(
            incomplete.with_findings().is_empty(),
            "{:?}",
            incomplete.with_findings()
        );
    }
}

#[test]
fn affected_checks_plan_a_phase_only_for_each_non_empty_test_list() {
    let harness = Harness::new("umbrella-test-phase-list");
    let mut inv = umbrella_invocation(&harness, &["check", "--output=text"]);
    let quality: Vec<&str> = UMBRELLA_PHASES.iter().map(|phase| phase.name()).collect();
    let tests = vec!["//a:plain_test".to_owned()];
    let coverage = vec!["//a:x_test".to_owned()];
    for (plain, covered, extra) in [
        (Vec::new(), Vec::new(), Vec::new()),
        (tests.clone(), Vec::new(), vec!["test"]),
        (Vec::new(), coverage.clone(), vec!["coverage"]),
        (tests, coverage, vec!["test", "coverage"]),
    ] {
        inv.affected_handoff = Some(AffectedHandoff {
            coverage_tests: covered,
            tests: plain,
            ..Default::default()
        });
        let request = inv.umbrella_request().expect("umbrella");
        let run = Run::new(&request);
        let labels: Vec<&str> = run.phases.iter().map(|&(_, label)| label).collect();
        let mut want = quality.clone();
        want.extend(extra);
        assert_eq!(labels, want);
        for (phase, invocation) in test_phases(&request) {
            assert_eq!(invocation.command, phase);
        }
    }
}

fn run_test_phase(harness: &Harness) -> (i32, PhaseKind) {
    let inv = umbrella_invocation(harness, &["test", "--output=text"]);
    let runner = harness.runner();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let run = execute_test_phase(&inv, harness.env(&runner, &mut out, &mut err));
    assert_eq!(run.effects, PhaseEffects::default());
    (run.code, run.kind)
}

#[test]
fn phase_reads_dx_test_completeness() {
    const FAILING_XML: &str = r#"<testsuites><testsuite name="s"><testcase name="fails" classname="c"><failure message="boom"/></testcase></testsuite></testsuites>"#;
    let failed_line = |uri: String| {
        test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "FAILED",
            configuration: None,
            cached: None,
            duration_millis: None,
            entries: &[(String::from("test.xml"), uri)],
        })
    };
    let harness = Harness::new("umbrella-test-phase-findings");
    let uri = write_bep_artifact(&harness, "test.xml", FAILING_XML.as_bytes());
    let harness_9 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![failed_line(uri)]),
        ..harness
    };
    assert_eq!(run_test_phase(&harness_9), (3i32, PhaseKind::Findings));

    let harness_8 = Harness::new("umbrella-test-phase-missing");
    let missing = format!("file://{}", harness_8.temp.join("absent.xml").display());
    let harness_7 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![failed_line(missing)]),
        ..harness_8
    };
    assert_eq!(run_test_phase(&harness_7), (3i32, PhaseKind::Incomplete));

    let harness_6 = Harness {
        bazel_code: 1,
        ..Harness::new("umbrella-test-phase-build-failed")
    };
    assert_eq!(run_test_phase(&harness_6), (1i32, PhaseKind::Incomplete));
}

#[test]
fn phase_reports_launch_failure_as_host() {
    let harness = Harness {
        io_error: true,
        ..Harness::new("umbrella-test-phase-launch")
    };
    assert_eq!(run_test_phase(&harness), (1i32, PhaseKind::Host));

    let harness_5 = Harness {
        signalled: true,
        ..Harness::new("umbrella-test-phase-signalled")
    };
    assert_eq!(run_test_phase(&harness_5), (1i32, PhaseKind::Host));

    let harness_4 = Harness {
        bazel_code: 1,
        ..Harness::new("umbrella-test-phase-launch-build-failed")
    };
    assert_eq!(run_test_phase(&harness_4), (1i32, PhaseKind::Incomplete));
}

#[test]
fn phase_reports_full_disk_as_host() {
    let harness = Harness {
        bazel_code: 36,
        free_disk_bytes: Some(1 << 20i32),
        ..Harness::new("umbrella-test-phase-disk-full")
    };
    assert_eq!(run_test_phase(&harness), (36i32, PhaseKind::Host));
}

fn check_with_failing_lint(name: &str, words: &[&str]) -> (Harness, i32, String, String) {
    let harness = Harness::umbrella_clean(name);
    let (artifact, _) = harness
        .staged_artifacts()
        .into_iter()
        .next()
        .expect("artifact");
    let findings = harness.valid_result(
        vec![Harness::diagnostic("unused", true)],
        vec![harness.replacement(b"y")],
    );
    let staged = staged_runner(
        &harness,
        vec![(artifact, findings)],
        harness.intended.clone(),
        1,
    );
    let inv = umbrella_invocation(&harness, words);
    let (code, out, err) = harness.execute_with(&inv, &staged);
    (harness, code, out, err)
}

#[test]
fn check_affected_hints_name_dx_check_apply_with_the_affected_flag() {
    let harness = Harness::umbrella_findings("umbrella-affected-hint");
    harness.write_source("test/BUILD.bazel", "");
    let mut inv = umbrella_invocation(&harness, &["check", "--affected", "--output=text"]);
    inv.affected = false;
    inv.targets = vec!["//test:corpus".to_owned(), "//test:other".to_owned()];
    inv.affected_handoff = Some(AffectedHandoff {
        format: vec!["//test:corpus".to_owned()],
        generate: vec!["//test/...".to_owned()],
        lint: vec!["//test:corpus".to_owned()],
        typecheck: vec!["//test:corpus".to_owned(), "//test:other".to_owned()],
        ..Default::default()
    });
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("file(s) need changes. Apply them with: dx check --apply --affected\n"),
        "{err}"
    );
    for stale in ["dx format --apply", "dx lint --apply", "//test:"] {
        assert!(!err.contains(stale), "{stale}: {err}");
    }
}

fn commits_harness(name: &str, config: &str, subject: &str) -> (Harness, Invocation) {
    let harness = Harness::umbrella_clean(name);
    let root = harness.workspace.clone();
    let git = |args: &[&str]| dx_test_scratch::git(&root, &root, args).unwrap();
    drop(git(&["init", "-q"]));
    drop(git(&["commit", "-q", "--allow-empty", "-m", "base"]));
    let base = git(&["rev-parse", "HEAD"]);
    harness.write_source("dx.toml", config);
    drop(git(&["add", "dx.toml"]));
    drop(git(&["commit", "-q", "-m", subject]));
    let mut inv = umbrella_invocation(&harness, &["check", "--affected", "--output=text"]);
    inv.affected = false;
    inv.targets = vec!["//test:corpus".to_owned()];
    inv.affected_handoff = Some(AffectedHandoff {
        base: Some(base),
        format: inv.targets.clone(),
        generate: vec!["//test/...".to_owned()],
        lint: inv.targets.clone(),
        ..Default::default()
    });
    (harness, inv)
}

#[test]
fn check_affected_reports_a_commit_that_is_not_conventional() {
    let (harness, inv) = commits_harness("umbrella-commits-bad", COMMITS_ON, "update stuff");
    harness.write_source("test/BUILD.bazel", "");
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("update stuff: not a conventional commit"),
        "{err}"
    );
}

#[test]
fn check_affected_accepts_conventional_commits() {
    let (harness, inv) = commits_harness("umbrella-commits-good", COMMITS_ON, "fix: update stuff");
    harness.write_source("test/BUILD.bazel", "");
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("conventional"), "{err}");
}

#[test]
fn check_affected_skips_the_commits_phase_without_the_key() {
    let (harness, inv) = commits_harness(
        "umbrella-commits-off",
        "schema_version = 1\n",
        "update stuff",
    );
    harness.write_source("test/BUILD.bazel", "");
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("conventional"), "{err}");
}

fn patches_harness(name: &str, version: &str, output: &str) -> (Harness, Invocation) {
    let harness = Harness::umbrella_clean(name);
    let root = harness.workspace.clone();
    let git = |args: &[&str]| dx_test_scratch::git(&root, &root, args).unwrap();
    drop(git(&["init", "-q"]));
    harness.write_source("MODULE.bazel", PATCHED_MODULE);
    harness.write_source("patches/upstream.py", "");
    drop(git(&["add", "-A"]));
    drop(git(&["commit", "-q", "-m", "base"]));
    let base = git(&["rev-parse", "HEAD"]);
    harness.write_source("MODULE.bazel", &PATCHED_MODULE.replace("1.0.0", version));
    drop(git(&["commit", "-q", "-am", "bump m"]));
    let mut inv = umbrella_invocation(&harness, &["check", "--affected", output]);
    inv.affected = false;
    inv.targets = vec!["//test:corpus".to_owned()];
    inv.affected_handoff = Some(AffectedHandoff {
        base: Some(base),
        format: inv.targets.clone(),
        generate: vec!["//test/...".to_owned()],
        lint: inv.targets.clone(),
        ..Default::default()
    });
    harness.write_source("test/BUILD.bazel", "");
    (harness, inv)
}

#[test]
fn check_affected_flags_a_patch_whose_fix_is_in_the_bumped_version() {
    let released = "{\"patches/m/a.patch\": [\"v1.1.0\"]}";
    let (harness, inv) = patches_harness("umbrella-patch-released", "1.1.0", "--output=text");
    let runner = Upstream {
        inner: harness.runner(),
        json: released,
        code: 0,
    };
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("dx: warning: patches: patches/m/a.patch: the upstream fix is in m 1.1.0; delete the patch\n"),
        "{err}"
    );
    let (harness_3, inv_3) = patches_harness("umbrella-patch-json", "1.1.0", "--output=json");
    let runner_3 = Upstream {
        inner: harness_3.runner(),
        json: released,
        code: 0,
    };
    let (code_3, out_3, err_3) = harness_3.execute_with(&inv_3, &runner_3);
    assert_eq!(code_3, 1i32, "{out_3}{err_3}");
    assert!(
        out_3.contains("\"code\":\"patch_upstream_released\""),
        "{out_3}"
    );
    let (harness_2, inv_2) = patches_harness("umbrella-patch-kept", "1.0.5", "--output=text");
    let runner_2 = Upstream {
        inner: harness_2.runner(),
        json: released,
        code: 0,
    };
    let (code_2, out_2, err_2) = harness_2.execute_with(&inv_2, &runner_2);
    assert_eq!(code_2, 0i32, "{out_2}{err_2}");
    assert!(!err_2.contains("patches:"), "{err_2}");
}

#[test]
fn check_affected_warns_when_the_upstream_check_cannot_run() {
    let (harness, inv) = patches_harness("umbrella-patch-broken", "1.1.0", "--output=text");
    let runner = Upstream {
        inner: harness.runner(),
        json: "",
        code: 2,
    };
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        err.contains(
            "dx: warning: patches: cannot check upstream fixes: //patches:upstream exited 2\n"
        ),
        "{err}"
    );
}

#[test]
fn check_affected_generate_runs_on_affected_packages() {
    let harness = Harness::umbrella_clean("umbrella-affected-generate");
    harness.write_source("test/BUILD.bazel", "");
    let mut inv = umbrella_invocation(&harness, &["check", "--affected", "--output=text"]);
    inv.affected = false;
    inv.targets = vec!["//test:corpus".to_owned(), "//test:other".to_owned()];
    inv.affected_handoff = Some(AffectedHandoff {
        format: vec!["//test:corpus".to_owned()],
        generate: vec!["//test/...".to_owned()],
        lint: vec!["//test:corpus".to_owned()],
        typecheck: vec!["//test:corpus".to_owned(), "//test:other".to_owned()],
        ..Default::default()
    });
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("Running generate for //test/..."), "{out}");
    assert!(!out.contains("Running generate for //..."), "{out}");
    let scopes: Vec<String> = harness
        .seen_env
        .borrow()
        .iter()
        .flatten()
        .filter(|&entry| {
            let key = &entry.0;
            key == GENERATE_ENV_SCOPE
        })
        .map(|entry| {
            let value = &entry.1;
            value.clone()
        })
        .collect();
    assert_eq!(
        scopes,
        vec![r#"[{"dirs":["test"],"element":"//test/..."}]"#.to_owned()],
        "{out}"
    );
}

#[test]
fn check_affected_skips_format_and_lint_when_their_scope_is_empty() {
    let harness = Harness::umbrella_clean("umbrella-affected-empty-lint");
    harness.write_source("test/BUILD.bazel", "");
    let mut inv = umbrella_invocation(&harness, &["check", "--affected", "--output=text"]);
    inv.affected = false;
    inv.targets = vec!["//test:corpus".to_owned()];
    inv.affected_handoff = Some(AffectedHandoff {
        generate: vec!["//test/...".to_owned()],
        typecheck: vec!["//test:corpus".to_owned()],
        ..Default::default()
    });
    let (code, out, err) = harness.execute_with(&inv, &harness.runner());
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(out.matches("no affected targets\n").count(), 2, "{out}");
    assert!(
        out.contains("Running typecheck analysis for //test:corpus"),
        "{out}"
    );
    for skipped in ["Running format analysis", "Running lint analysis", "//..."] {
        assert!(!out.contains(skipped), "{skipped}: {out}");
    }
}

#[test]
fn check_target_hints_name_dx_check_apply_with_the_user_patterns() {
    let harness = Harness::umbrella_findings("umbrella-target-hint");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("file(s) need changes. Apply them with: dx check --apply //test:corpus\n"),
        "{err}"
    );
    assert!(!err.contains("dx format --apply"), "{err}");
}

#[test]
fn check_findings_phases_keep_their_findings_in_a_complete_report() {
    let (harness, code, out, err) = check_with_failing_lint(
        "umbrella-failed-lint",
        &["check", "--output=json", "--report=sarif=out.sarif"],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let report = *events_of_kind(&events, "report")
        .last()
        .expect("umbrella report");
    assert_eq!(report["results_complete"], serde_json::json!(true));
    let finished = *events_of_kind(&events, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(true));
    let runs = merged_runs(&harness);
    assert_eq!(runs.len(), 2, "lint and typecheck captures are retained");
    assert!(
        runs[0]["results"]
            .as_array()
            .is_some_and(|results| !results.is_empty()),
        "{runs:?}"
    );
    let skipped: Vec<&str> = events_of_kind(&events, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_skipped")
        .map(|notice| notice["correlation"].as_str().expect("correlation"))
        .collect();
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(
        events_of_kind(&events, "error").is_empty(),
        "a findings failure is not a collection failure: {out}"
    );
}

#[test]
fn check_failed_phase_with_a_failed_report_write_keeps_its_exit() {
    let (_, code, out, err) = check_with_failing_lint(
        "umbrella-failed-lint-write",
        &[
            "check",
            "--output=text",
            "--report=sarif=missing-dir/out.sarif",
        ],
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("report_failed"), "{err}");
}

#[test]
fn collector_keeps_what_a_failed_phase_wrote() {
    let dir = temp_dir("umbrella-collector-failed");
    let good = dir.path().join("good.sarif");
    let bad = dir.path().join("bad.sarif");
    let missing = dir.path().join("missing.sarif");
    fs::write(
        &good,
        reports::render_sarif(&["lint-tool".to_owned()], &[], &BTreeMap::new(), true)
            .expect("render"),
    )
    .expect("good capture");
    fs::write(&bad, b"{").expect("bad capture");
    for (path, expected) in [
        (&good, Vec::new()),
        (&bad, vec![("lint", "sarif capture is malformed")]),
        (&missing, Vec::new()),
    ] {
        let mut collector = PhaseCollector::default();
        collector.plan(Command::Lint, "lint");
        collector.require_capture(0, path.clone());
        collector.record_exit(0, 1, PhaseKind::Tool);
        collector.collect();
        assert_eq!(collector.collection_failures(), expected);
        assert!(!collector.complete());
        let document: Value = serde_json::from_str(&collector.document()).expect("JSON");
        assert_eq!(
            document["runs"].as_array().expect("runs").len(),
            usize::from(path == &good)
        );
    }
}

#[test]
fn collector_ignores_a_capture_a_failed_phase_never_owed() {
    let mut collector = PhaseCollector::default();
    for phase in UMBRELLA_PHASES {
        collector.plan(phase, phase.name());
    }
    collector.record_exit(0, 0, PhaseKind::Clean);
    collector.require_capture(1, PathBuf::from("/nonexistent/format.sarif"));
    collector.record_exit(1, 1, PhaseKind::Tool);
    collector.skip_remaining(String::new());
    collector.collect();
    assert_eq!(collector.collection_failures(), Vec::new());
    assert_eq!(
        collector.reasons(),
        vec![
            "format failed".to_owned(),
            "lint skipped".to_owned(),
            "typecheck skipped".to_owned(),
        ]
    );
    assert_eq!(collector.skipped(), vec!["lint", "typecheck"]);
    collector.cleanup();
}

#[test]
fn check_failure_after_findings_keeps_both_facts() {
    let harness = Harness::umbrella_findings("umbrella-failure-after-findings");
    let runner = fail_shared_build_under(&harness, TYPECHECK_ASPECT, 1);
    let inv = umbrella_invocation(
        &harness,
        &["check", "--output=text", "--report=sarif=out.sarif"],
    );
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains(
            "dx: phases: generate failed, format findings, lint findings, typecheck failed"
        ),
        "{err}"
    );
    assert!(
        out.contains("(incomplete: generate failed, typecheck failed)"),
        "{out}"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        2,
        "generate and the shared build"
    );
    assert_eq!(
        merged_runs(&harness).len(),
        2,
        "lint and the failed typecheck each wrote a capture"
    );
}

#[test]
fn check_later_clean_phases_never_clear_earlier_findings() {
    let harness = Harness::umbrella_clean("umbrella-later-clean");
    let mut events = aspect_events(&harness, FORMAT_ASPECT, "format finding", true);
    events.extend(aspect_events(&harness, LINT_ASPECT, "", true));
    events.extend(aspect_events(&harness, TYPECHECK_ASPECT, "", true));
    let runner = AspectRunner {
        builds: RefCell::new(Vec::new()),
        events,
        inner: harness.runner(),
    };
    let inv = umbrella_invocation(&harness, &["check", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    let events_2 = json_events(&out);
    let findings: Vec<&str> = events_of_kind(&events_2, "notice")
        .iter()
        .filter(|notice| notice["code"] == "umbrella_phase_findings")
        .map(|notice| notice["correlation"].as_str().expect("correlation"))
        .collect();
    assert_eq!(findings, vec!["check/format"]);
    let finished = *events_of_kind(&events_2, "command_finished")
        .last()
        .expect("umbrella finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(true));
}

#[test]
fn check_below_threshold_findings_keep_every_phase_clean() {
    let mut harness = Harness::umbrella_clean("umbrella-below-threshold");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![Harness::diagnostic("unused", true)], vec![]),
    ));
    let (code, out, err) = harness.run(&["check", "--output=text", "--fail-on=error"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("dx: phases"), "{err}");
    assert_eq!(
        harness.seen_env.borrow().len(),
        2,
        "generate and the shared build"
    );
}

#[test]
fn check_stops_on_a_rejected_scope_before_any_later_phase() {
    let harness = Harness::umbrella_findings("umbrella-bad-scope");
    let (code, out, err) = harness.run(&["check", "--output=text", "no/such/dir"]);
    assert_eq!(code, 2i32, "{out}{err}");
    assert!(
        err.contains("dx: phases: generate failed, format skipped"),
        "{err}"
    );
    assert!(harness.seen_env.borrow().is_empty(), "{out}{err}");
}

#[test]
fn check_reports_a_generate_exit_without_changes_as_a_tool_failure() {
    let mut harness = Harness::umbrella_clean("umbrella-generate-tool-failure");
    harness.generate_code = Some(1i32);
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("generate failed") && !err.contains("generate findings"),
        "{out}{err}"
    );
}

#[test]
fn check_reports_a_generate_exit_with_changes_but_no_patch_as_a_tool_failure() {
    let mut harness = Harness::umbrella_clean("umbrella-generate-no-patch");
    harness.generate_code = Some(1i32);
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("src/BUILD.bazel", b"old\n", b"new\n"),
        "",
    ));
    let (code, out, err) = harness.run(&["check", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("generate failed") && !err.contains("generate findings"),
        "{out}{err}"
    );
}

#[test]
fn check_reports_generate_drift_first_and_runs_every_phase() {
    let mut harness = Harness::umbrella_clean("umbrella-generate-drift");
    harness.generate_code = Some(1i32);
    harness.patch = Some(b"--- a\n+++ b\n".to_vec());
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("src/BUILD.bazel", b"old\n", b"new\n"),
        "",
    ));
    let (code, out, err) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let finished: Vec<(String, i64)> = events_of_kind(&events, "phase_finished")
        .iter()
        .map(|event| {
            (
                event["phase"].as_str().expect("phase").to_owned(),
                event["exit_code"].as_i64().expect("exit"),
            )
        })
        .collect();
    assert_eq!(
        finished,
        [
            ("generate".to_owned(), 1),
            ("format".to_owned(), 0),
            ("lint".to_owned(), 0),
            ("typecheck".to_owned(), 0)
        ]
    );
    let changes = events_of_kind(&events, "change");
    assert_eq!(changes.len(), 1, "{out}");
    assert_eq!(changes[0]["path"], "src/BUILD.bazel");
    assert_eq!(changes[0]["effect"], "proposed");
    assert!(events_of_kind(&events, "mutation").is_empty(), "{out}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    assert!(!harness.workspace.join("src/BUILD.bazel").exists());
    let last = events.last().expect("last");
    assert_eq!(last["exit_code"], 1i32, "{out}");
    assert_eq!(last["results_complete"], true, "{out}");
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
    assert_eq!(runner.generate_launches.get(), 2, "apply plus its re-check");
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
        5,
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
        (&findings, &["check", "--output=json"][..]),
        (&checked, &["check", "--output=json"][..]),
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
        5,
    );
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    staged.clean_files = staged
        .apply_files
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    staged.clean_from = 1;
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
    assert_eq!(runner.launches.get(), 4, "{out}");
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
        5,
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
        5,
    );
    staged.clean_files = staged
        .apply_files
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    staged.clean_from = 1;
    let runner = FailFrom {
        inner: staged,
        from: 4,
        to: Some(5),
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
    assert_eq!(runner.launches.get(), 6, "{out}{err}");
}

#[test]
fn phase_kind_stops_on_selection_host_cancel_or_failed_generate() {
    for kind in [
        PhaseKind::Clean,
        PhaseKind::Findings,
        PhaseKind::NonConvergence,
        PhaseKind::Tool,
        PhaseKind::Incomplete,
        PhaseKind::Report,
    ] {
        assert!(kind.continues(false), "{kind:?}");
        assert!(kind.continues(true), "{kind:?}");
        assert!(!kind.stop_reason().is_empty(), "expected non-empty");
    }
    for kind in [
        PhaseKind::Selection,
        PhaseKind::Host,
        PhaseKind::Cancelled,
        PhaseKind::GenerateFailed,
    ] {
        assert!(!kind.continues(false), "{kind:?}");
        assert!(!kind.continues(true), "{kind:?}");
        assert!(!kind.stop_reason().is_empty(), "expected non-empty");
    }
    assert!(PhaseKind::Compile.continues(false));
    assert!(!PhaseKind::Compile.continues(true));
    assert_eq!(PhaseKind::Compile.stop_reason(), "failed to compile");
}

#[test]
fn parse_capture_keeps_only_well_formed_documents() {
    let document = reports::render_sarif(&["lint-tool".to_owned()], &[], &BTreeMap::new(), true)
        .expect("render");
    let parsed = parse_capture(document.as_bytes()).expect("round trip");
    assert_eq!(parsed["version"], serde_json::json!("2.1.0"));
    assert_eq!(parse_capture(b"   "), Err(CaptureState::Malformed));
    assert_eq!(parse_capture(b"null"), Err(CaptureState::Malformed));
    assert_eq!(
        parse_capture(br#"{"runs":[],"$schema":"x"}"#),
        Err(CaptureState::Malformed),
        "a run needs a tool"
    );
    assert_eq!(
        parse_capture(br#"{"runs":[]}"#),
        Err(CaptureState::Malformed),
        "a document without a version is not SARIF 2.1.0"
    );
}

fn graph_calls(harness: &Harness) -> usize {
    harness
        .query
        .calls
        .borrow()
        .iter()
        .filter(|argv| argv.last().map(String::as_str) == Some("kind('rule', //...)"))
        .count()
}

fn pkg_harness(name: &str) -> Harness {
    let harness = Harness::umbrella_clean(name);
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/a.py", "x = 1\n");
    harness
}

#[test]
fn fix_apply_on_a_file_writes_no_other_file() {
    let mut harness = pkg_harness("umbrella-apply-file-scope");
    harness.write_source("other/BUILD.bazel", "abc\n");
    let files = [
        intended_modify("other/BUILD.bazel", b"abc\n", b"xyz\n"),
        intended_modify("pkg/BUILD.bazel", b"", b"py_library()\n"),
    ];
    harness.intended = Some(intended_witness("check", true, &files.join(","), ""));
    harness
        .query
        .script_graph(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]);
    let (code, out, err) = harness.run(&["check", "--apply", "--output=text", "pkg/a.py"]);
    let read = |path: &str| fs::read_to_string(harness.workspace.join(path)).expect("read");
    assert_eq!(read("other/BUILD.bazel"), "abc\n", "{out}{err}");
    assert_eq!(read("pkg/BUILD.bazel"), "py_library()\n", "{out}{err}");
    assert_eq!(read("pkg/a.py"), "x = 1\n", "{out}{err}");
    assert_ne!(code, 0i32, "the unwritten change is reported: {out}{err}");
    assert!(
        format!("{out}{err}").contains("other/BUILD.bazel"),
        "{out}{err}"
    );
}

#[test]
fn check_loads_the_rule_graph_once_across_phases() {
    let harness = pkg_harness("umbrella-graph-once-check");
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:extra", &["//pkg:a.py"], &[]),
    ]);
    let (code, out, err) = harness.run(&["check", "--output=text", "pkg/a.py"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        harness.seen_env.borrow().len(),
        2,
        "generate and the shared build"
    );
    assert_eq!(
        out.matches("for //pkg:extra //pkg:lib").count(),
        3,
        "every analysis phase plans the same owners: {out}"
    );
    assert!(out.contains("Running generate for //pkg:all"), "{out}");
    assert_eq!(graph_calls(&harness), 1, "one graph load for the run");
}

#[test]
fn fix_apply_reloads_the_rule_graph_after_a_write() {
    let mut harness = pkg_harness("umbrella-graph-reload");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement_in("pkg/a.py", b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness
        .query
        .script_graph(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]);
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:new", &["//pkg:a.py"], &[]),
    ]);
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:new", &["//pkg:a.py"], &[]),
    ]);
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:new", &["//pkg:a.py"], &[]),
    ]);
    let staged = harness.staged_artifacts();
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    let (_, out, err) = fix_apply_with_staged_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &["check", "--apply", "--output=text", "pkg/a.py"],
    );
    assert!(
        graph_calls(&harness) >= 2,
        "a phase that applied edits invalidates the graph: {out}{err}"
    );
    assert!(
        out.contains("//pkg:new"),
        "later plans see the new owner: {out}"
    );
}
