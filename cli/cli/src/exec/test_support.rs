#[cfg(test)]
mod scope_exclude_tests {
    use super::*;

    const DX_TOML: &str = "schema_version = 1\n[scope]\nexclude = [\"//third_party/...\"]\n";

    fn excluding_harness(name: &str) -> Harness {
        let mut harness = Harness::new(name);
        harness.write_source("dx.toml", DX_TOML);
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![], vec![]),
        ));
        harness
    }

    fn labels_of(argv: &[String]) -> Vec<String> {
        let start = argv.iter().position(|arg| arg == "--").expect("separator") + 1;
        argv[start..].to_vec()
    }

    #[test]
    fn every_family_leaves_excluded_packages_out_of_bazel() {
        for command in ["build", "test", "coverage", "lint", "format"] {
            let harness = excluding_harness(&format!("exclude-{command}"));
            let (_, _, err) = harness.run(&[command, "--output=text"]);
            let builds = harness.build_argv.borrow();
            let argv = builds.last().unwrap_or_else(|| panic!("{command}: {err}"));
            assert_eq!(
                labels_of(argv),
                ["//...", "-//third_party/..."],
                "{command}: {argv:?}"
            );
            assert!(
                !argv
                    .iter()
                    .any(|arg| arg.starts_with("--") && arg.contains("third_party")),
                "{command}: no Bazel flag names the exclude: {argv:?}"
            );
        }
    }

    #[test]
    fn a_named_label_under_an_exclude_runs_with_a_notice() {
        let harness = excluding_harness("exclude-named");
        let (_, _, err) = harness.run(&["build", "//third_party/x:y", "--output=text"]);
        let builds = harness.build_argv.borrow();
        let argv = builds.last().expect("build ran");
        assert_eq!(argv.last().map(String::as_str), Some("//third_party/x:y"));
        assert!(!argv.contains(&"--".to_owned()), "{argv:?}");
        assert!(
            err.contains("dx: scope_excluded: //third_party/x:y"),
            "{err}"
        );
    }

    #[test]
    fn a_bad_exclude_fails_before_bazel_runs() {
        let harness = Harness::new("exclude-bad");
        harness.write_source(
            "dx.toml",
            "schema_version = 1\n[scope]\nexclude = [\"oops\"]\n",
        );
        let (code, _, err) = harness.run(&["build", "--output=text"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("invalid dx.toml"), "{err}");
        assert!(harness.build_argv.borrow().is_empty());
    }
}

use super::{ActionTally, Env, execute};
pub(crate) use crate::test_support::parsed as invocation;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use core::cell::{Cell, RefCell};
#[cfg(unix)]
use core::time::Duration;
use dx_audit::secrets::BASE_CONFIG_PATH;
use dx_exec_quality_testing as quality;
pub(crate) use dx_exec_quality_testing::{FailingWrites, LAST_EVENT};
#[cfg(unix)]
use dx_os_sys::fd;
use dx_path::state;
use dx_plan::args;
use dx_plan::args::Invocation;
use dx_plan::args::help;
use dx_plan::plan;
use dx_plan::plan::GENERATE_ENV_INTENDED;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::{ChildStatus, Runner};
use dx_setup::{
    ENVIRONMENTS_DIR_NAME, GENERATED_DIR_NAME, GenerationId, SetupPair, commit_pair, setup_hex,
};
use dx_testing::cli;
pub(crate) use dx_testing::cli::{
    event, event_kinds, events_of_kind, graph_rule, graph_rule_of_kind, json_events,
};
use quality_result::proto;
use quality_result::proto::FileSnapshot;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process;
#[cfg(unix)]
use std::time::Instant;

pub(crate) const TEST_AUDIT_TODAY: &str = "2026-01-15";
pub(crate) const RENDERED_E0308: &str =
    "\u{1b}[0m\u{1b}[1m\u{1b}[38;5;9merror[E0308]\u{1b}[0m\u{1b}[1m: mismatched types\u{1b}[0m
\u{1b}[0m \u{1b}[0m\u{1b}[1m\u{1b}[38;5;12m--> \u{1b}[0mapp/src/main.rs:4:26
\u{1b}[0m  \u{1b}[0m\u{1b}[1m\u{1b}[38;5;12m|\u{1b}[0m
\u{1b}[0m4\u{1b}[0m \u{1b}[0m\u{1b}[1m\u{1b}[38;5;12m|\u{1b}[0m fn _dx_broken() -> u32 { \"x\" }
\u{1b}[0m \u{1b}[0m\u{1b}[1m\u{1b}[38;5;12m|\u{1b}[0m                    \u{1b}[1m\u{1b}[38;5;9m^^^\u{1b}[0m expected `u32`, found `&str`

\u{1b}[0m\u{1b}[1m\u{1b}[38;5;9merror\u{1b}[0m\u{1b}[1m: aborting due to 1 previous error\u{1b}[0m
";
pub(crate) const FORMAT_ASPECT: &str =
    r#"@@+dx_quality+dx_quality//:bundles.bzl%format[unsafe_fixes="false"]"#;
pub(crate) const LINT_ASPECT: &str =
    r#"@@+dx_quality+dx_quality//:bundles.bzl%lint[unsafe_fixes="false"]"#;
pub(crate) const TYPECHECK_ASPECT: &str =
    r#"@@+dx_quality+dx_quality//:bundles.bzl%typecheck[unsafe_fixes="false"]"#;

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag switches one fake behavior"
)]
pub(crate) struct Harness {
    pub _temp_guard: tempfile::TempDir,
    pub _workspace_guard: tempfile::TempDir,
    pub actions: ActionTally,
    pub app_code: Option<i32>,
    pub app_signal: Option<i32>,
    pub audit_today: Option<String>,
    pub bazel_code: i32,
    /// Raw bytes written after the `raw_bep` events, such as a cut-off or undecodable frame.
    pub bep_tail: Vec<u8>,
    pub build_argv: Rc<RefCell<Vec<Vec<String>>>>,
    pub build_metrics: Option<String>,
    pub cwd: PathBuf,
    pub edit_commit_json: Option<String>,
    pub fail_target: bool,
    pub failed_labels: Vec<String>,
    pub free_disk_bytes: Option<u64>,
    pub generate_code: Option<i32>,
    pub intended: Option<Vec<u8>>,
    pub io_error: bool,
    pub launch_codes: Vec<i32>,
    pub patch: Option<Vec<u8>>,
    pub pinned_tools: BTreeMap<String, dx_process::PinnedVar>,
    pub proc_root: PathBuf,
    pub query: ScriptQuery,
    pub raw_bep: Option<Vec<String>>,
    pub recorded_lock: Option<Vec<u8>>,
    pub results: BTreeMap<String, Vec<u8>>,
    pub seen_cwd: Rc<RefCell<Vec<PathBuf>>>,
    #[expect(clippy::type_complexity, reason = "the type is spelled out once")]
    pub seen_env: Rc<RefCell<Vec<Vec<(String, String)>>>>,
    pub signalled: bool,
    pub skip_bep: bool,
    pub temp: PathBuf,
    pub unterminated_bep: bool,
    pub workspace: PathBuf,
}

#[derive(Default)]
pub(crate) struct ScriptQuery {
    pub calls: RefCell<Vec<Vec<String>>>,
    pub checkout_git_outputs: RefCell<Vec<QueryResult>>,
    pub expressions: RefCell<Vec<String>>,
    pub free_disk_bytes: Cell<Option<u64>>,
    pub git_calls: RefCell<Vec<Vec<String>>>,
    pub git_outputs: RefCell<Vec<QueryResult>>,
    pub images_outputs: RefCell<Vec<QueryResult>>,
    pub info: RefCell<Option<QueryResult>>,
    pub info_calls: RefCell<Vec<Vec<String>>>,
    pub outputs: RefCell<Vec<QueryResult>>,
    pub standing_sources: RefCell<Option<QueryResult>>,
    pub test_support_expressions: RefCell<Vec<String>>,
    pub test_support_outputs: RefCell<Vec<QueryResult>>,
}

impl ScriptQuery {
    pub(crate) fn script_checkout_git(&self, code: i32, stdout: &str) {
        self.checkout_git_outputs.borrow_mut().push(QueryResult {
            code: Some(code),
            stderr: Vec::new(),
            stdout: stdout.as_bytes().to_vec(),
        });
    }

    pub(crate) fn script_failure(&self, code: i32, stderr: &str) {
        self.outputs.borrow_mut().push(QueryResult {
            code: Some(code),
            stderr: stderr.as_bytes().to_vec(),
            stdout: Vec::new(),
        });
    }

    pub(crate) fn script_git(&self, code: i32, stdout: &str) {
        self.git_outputs.borrow_mut().push(QueryResult {
            code: Some(code),
            stderr: Vec::new(),
            stdout: stdout.as_bytes().to_vec(),
        });
    }

    pub(crate) fn script_graph(&self, rules: &[String]) {
        self.script_stdout(&cli::graph_stdout(rules));
    }

    pub(crate) fn script_images(&self, stdout: &str) {
        self.images_outputs.borrow_mut().push(QueryResult {
            code: Some(0i32),
            stderr: Vec::new(),
            stdout: stdout.as_bytes().to_vec(),
        });
    }

    pub(crate) fn script_info(&self, output: &str) {
        drop(self.info.replace(Some(QueryResult {
            code: Some(0i32),
            stderr: Vec::new(),
            stdout: output.as_bytes().to_vec(),
        })));
    }

    pub(crate) fn script_stdout(&self, owners: &str) {
        self.outputs.borrow_mut().push(QueryResult {
            code: Some(0i32),
            stderr: Vec::new(),
            stdout: owners.as_bytes().to_vec(),
        });
    }

    pub(crate) fn script_test_support(&self, stdout: &str) {
        self.test_support_outputs.borrow_mut().push(QueryResult {
            code: Some(0i32),
            stderr: Vec::new(),
            stdout: stdout.as_bytes().to_vec(),
        });
    }

    pub(crate) fn stand_sources(&self, code: i32, labels: &[&str]) {
        *self.standing_sources.borrow_mut() = Some(QueryResult {
            code: Some(code),
            stderr: Vec::new(),
            stdout: labels
                .iter()
                .map(|label| format!("{label}\n"))
                .collect::<String>()
                .into_bytes(),
        });
    }
}

impl QueryRunner for ScriptQuery {
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        self.free_disk_bytes.get()
    }

    fn run_info(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.info_calls.borrow_mut().push(argv.to_vec());
        Ok(self.info.borrow().clone().unwrap_or(QueryResult {
            code: Some(0),
            stderr: Vec::new(),
            stdout: Vec::new(),
        }))
    }

    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        if argv.first().map(String::as_str) == Some("git")
            && argv.iter().any(|arg| {
                [
                    "--is-inside-work-tree",
                    "--cached",
                    "--porcelain",
                    "HEAD^{commit}",
                ]
                .contains(&arg.as_str())
            })
        {
            let mut outputs = self.checkout_git_outputs.borrow_mut();
            if outputs.is_empty() {
                return Err(io::Error::other("unscripted checkout query"));
            }
            return Ok(outputs.remove(0));
        }
        if argv.first().map(String::as_str) == Some("git") {
            self.git_calls.borrow_mut().push(argv.to_vec());
            let mut outputs = self.git_outputs.borrow_mut();
            if outputs.is_empty() {
                return Err(io::Error::other("unscripted git query"));
            }
            return Ok(outputs.remove(0));
        }
        let expression = match argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--query_file="))
        {
            Some(path) => std::fs::read_to_string(path)?,
            None => argv.last().cloned().unwrap_or_default(),
        };
        if expression.contains("attr(testonly, 1, $s)") {
            self.test_support_expressions.borrow_mut().push(expression);
            let mut outputs = self.test_support_outputs.borrow_mut();
            if outputs.is_empty() {
                return Ok(QueryResult {
                    code: Some(0),
                    stderr: Vec::new(),
                    stdout: Vec::new(),
                });
            }
            return Ok(outputs.remove(0));
        }
        self.expressions.borrow_mut().push(expression.clone());
        self.calls.borrow_mut().push(argv.to_vec());
        if expression.contains("\"_oci_config\"")
            || argv.iter().any(|arg| arg == "--output_groups=dx_oci_image")
        {
            let mut outputs = self.images_outputs.borrow_mut();
            if outputs.is_empty() {
                return Ok(QueryResult {
                    code: Some(0),
                    stderr: Vec::new(),
                    stdout: Vec::new(),
                });
            }
            return Ok(outputs.remove(0));
        }
        let mut outputs = self.outputs.borrow_mut();
        if outputs.is_empty() {
            if let Some(sources) = self.standing_sources.borrow().as_ref()
                && expression.contains("kind('source file'")
            {
                return Ok(sources.clone());
            }
            if argv.iter().any(|arg| {
                arg.starts_with("--starlark:expr=") && arg.contains("IncompatiblePlatformProvider")
            }) {
                return Ok(QueryResult {
                    code: Some(0),
                    stderr: Vec::new(),
                    stdout: Vec::new(),
                });
            }
            return Err(io::Error::other("unscripted query"));
        }
        Ok(outputs.remove(0))
    }
}

impl Harness {
    pub(crate) fn diagnostic(message: &str, fixable: bool) -> proto::Diagnostic {
        quality::diagnostic(message, fixable)
    }

    pub(crate) fn diagnostic_with(
        severity: i32,
        tool: &str,
        path: &str,
        message: &str,
        fixable: bool,
    ) -> proto::Diagnostic {
        quality::diagnostic_with(severity, tool, path, message, fixable)
    }

    pub(crate) fn env<'input>(
        &'input self,
        runner: &'input dyn Runner,
        out: &'input mut Vec<u8>,
        err: &'input mut Vec<u8>,
    ) -> Env<'input> {
        self.env_with(runner, out, err)
    }

    pub(crate) fn env_with<'input, O, E>(
        &'input self,
        runner: &'input dyn Runner,
        out: &'input mut O,
        err: &'input mut E,
    ) -> Env<'input>
    where
        O: io::Write,
        E: io::Write,
    {
        self.query.free_disk_bytes.set(self.free_disk_bytes);
        Env {
            workspace: &self.workspace,
            runner,
            query_runner: &self.query,
            temp_dir: &self.temp,
            pid: process::id(),
            nonce: 0,
            out,
            err,
            ci: false,
            audit_today: self.audit_today.as_deref(),
            actions: &self.actions,
            proc_root: &self.proc_root,
            edit_commit_json: self.edit_commit_json.as_deref(),
        }
    }

    pub(crate) fn execute_with<R>(&self, inv: &Invocation, runner: &R) -> (i32, String, String)
    where
        R: Runner,
    {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = execute(inv, self.env(runner, &mut out, &mut err));
        (
            code,
            String::from_utf8(out).expect("stdout"),
            String::from_utf8(err).expect("stderr"),
        )
    }

    fn last_event(&self) -> String {
        self.build_metrics
            .clone()
            .unwrap_or_else(|| LAST_EVENT.to_owned())
    }

    pub(crate) fn new(name: &str) -> Self {
        let workspace_guard = temp_dir(&format!("{name}-ws"));
        let temp_guard = temp_dir(&format!("{name}-tmp"));
        let workspace = workspace_guard.path().to_path_buf();
        let temp = temp_guard.path().to_path_buf();
        let cwd = workspace.clone();
        dx_testing::empty_git_repo(&workspace);
        let base = workspace.join(BASE_CONFIG_PATH);
        std::fs::create_dir_all(base.parent().expect("parent")).expect("base dir");
        std::fs::write(base, "[extend]\nuseDefault = true\n").expect("write gitleaks base");
        Self {
            _temp_guard: temp_guard,
            _workspace_guard: workspace_guard,
            actions: ActionTally::default(),
            app_code: None,
            app_signal: None,
            audit_today: Some(TEST_AUDIT_TODAY.to_owned()),
            bazel_code: 0i32,
            bep_tail: Vec::new(),
            build_argv: Rc::new(RefCell::new(Vec::new())),
            build_metrics: None,
            cwd,
            edit_commit_json: None,
            fail_target: false,
            failed_labels: Vec::new(),
            free_disk_bytes: None,
            generate_code: None,
            intended: None,
            io_error: false,
            launch_codes: Vec::new(),
            patch: None,
            pinned_tools: BTreeMap::new(),
            proc_root: PathBuf::from("/proc"),
            query: ScriptQuery {
                calls: RefCell::new(Vec::new()),
                checkout_git_outputs: RefCell::new(Vec::new()),
                expressions: RefCell::new(Vec::new()),
                free_disk_bytes: Cell::new(None),
                git_calls: RefCell::new(Vec::new()),
                git_outputs: RefCell::new(Vec::new()),
                images_outputs: RefCell::new(Vec::new()),
                info: RefCell::new(None),
                info_calls: RefCell::new(Vec::new()),
                outputs: RefCell::new(Vec::new()),
                standing_sources: RefCell::new(None),
                test_support_expressions: RefCell::new(Vec::new()),
                test_support_outputs: RefCell::new(Vec::new()),
            },
            raw_bep: None,
            recorded_lock: None,
            results: BTreeMap::new(),
            seen_cwd: Rc::new(RefCell::new(Vec::new())),
            seen_env: Rc::new(RefCell::new(Vec::new())),
            signalled: false,
            skip_bep: false,
            temp,
            unterminated_bep: false,
            workspace,
        }
    }

    pub(crate) fn parse_words(&self, words: &[&str], ci: bool) -> Result<Invocation, String> {
        let inv = args::parse_with_ci(&cli::strings(words), &|_| None, ci)
            .map_err(|error| format!("dx: {error}\n{}\n", help::usage_banner()))?;
        args::apply_here(&inv, &self.workspace, &self.cwd)
            .map_err(|detail| format!("dx: {detail}\n"))
    }

    pub(crate) fn paths_result(&self, paths: &[&str], changes: Vec<proto::FileEdits>) -> Vec<u8> {
        quality::paths_result(&self.workspace, paths, changes)
    }

    pub(crate) fn probe_streams<O, E>(
        &self,
        inv: &Invocation,
        codes: &[Option<i32>],
        out: &mut O,
        err: &mut E,
    ) -> ProbeRun
    where
        O: io::Write,
        E: io::Write,
    {
        let probe = ArgvProbe {
            codes: codes.to_vec(),
            free_disk_bytes: self.free_disk_bytes,
            seen: Rc::new(RefCell::new(Vec::new())),
            seen_env: Rc::clone(&self.seen_env),
        };
        let code = execute(inv, self.env_with(&probe, out, err));
        let argv = probe.seen.borrow().clone();
        ProbeRun {
            argv,
            code,
            out: String::new(),
        }
    }

    pub(crate) fn probe_with(&self, inv: &Invocation, codes: &[Option<i32>]) -> ProbeRun {
        let mut out = Vec::new();
        let mut run = self.probe_streams(inv, codes, &mut out, &mut Vec::new());
        run.out = String::from_utf8(out).expect("stdout");
        run
    }

    pub(crate) fn replacement(&self, replacement: &[u8]) -> proto::FileEdits {
        quality::replacement_in(&self.workspace, "src/a.py", replacement)
    }

    #[expect(clippy::unused_self, reason = "Harness methods keep one call shape")]
    pub(crate) fn replacement_at(
        &self,
        path: &str,
        original_digest: Vec<u8>,
        edits: Vec<proto::Edit>,
    ) -> proto::FileEdits {
        quality::replacement_at(path, original_digest, edits)
    }

    pub(crate) fn replacement_in(&self, path: &str, replacement: &[u8]) -> proto::FileEdits {
        quality::replacement_in(&self.workspace, path, replacement)
    }

    #[expect(clippy::unused_self, reason = "Harness methods keep one call shape")]
    pub(crate) fn result_full(
        &self,
        initial: Vec<proto::Diagnostic>,
        terminal: Vec<proto::Diagnostic>,
        replacements: Vec<proto::FileEdits>,
        snapshots: Vec<FileSnapshot>,
    ) -> Vec<u8> {
        quality::result_full(initial, terminal, replacements, snapshots)
    }

    pub(crate) fn run(&self, words: &[&str]) -> (i32, String, String) {
        self.run_with_ci(words, false)
    }

    pub(crate) fn run_streams<R, O, E>(
        &self,
        inv: &Invocation,
        runner: &R,
        out: &mut O,
        err: &mut E,
    ) -> i32
    where
        R: Runner,
        O: io::Write,
        E: io::Write,
    {
        execute(inv, self.env_with(runner, out, err))
    }

    pub(crate) fn run_with_ci(&self, words: &[&str], ci: bool) -> (i32, String, String) {
        let inv = match self.parse_words(words, ci) {
            Ok(inv) => inv,
            Err(detail) => return (2, String::new(), detail),
        };
        let runner = self.runner();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut env = self.env(&runner, &mut out, &mut err);
        env.ci = ci;
        let code = execute(&inv, env);
        (
            code,
            String::from_utf8(out).expect("stdout"),
            String::from_utf8(err).expect("stderr"),
        )
    }

    pub(crate) fn run_with_fs(
        &self,
        words: &[&str],
        fs: &dyn dx_apply::FileSystem,
    ) -> (i32, String, String) {
        let inv = match self.parse_words(words, false) {
            Ok(inv) => inv,
            Err(detail) => return (2, String::new(), detail),
        };
        let request = inv.quality_request().expect("quality request");
        let runner = self.runner();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let run = dx_exec_quality::execute_quality_phase_with_fs(
            &request,
            self.env(&runner, &mut out, &mut err),
            fs,
            None,
        );
        (
            run.code,
            String::from_utf8(out).expect("stdout"),
            String::from_utf8(err).expect("stderr"),
        )
    }

    pub(crate) fn runner(&self) -> FakeRunner {
        if let Some(raw) = self.raw_bep.as_ref() {
            let mut bep = encode_bep(&raw.join("\n")).expect("fake build events");
            bep.extend_from_slice(&self.bep_tail);
            if !self.unterminated_bep {
                bep.extend(encode_bep(&self.last_event()).expect("last build event"));
            }
            return FakeRunner {
                app_code: self.app_code,
                app_signal: self.app_signal,
                bep,
                build_argv: Rc::clone(&self.build_argv),
                code: Some(self.bazel_code),
                free_disk_bytes: self.free_disk_bytes,
                generate_code: self.generate_code,
                intended: self.intended.clone(),
                io_error: self.io_error,
                launch_codes: self.launch_codes.clone(),
                patch: self.patch.clone(),
                pinned_tools: self.pinned_tools.clone(),
                recorded_lock: self.recorded_lock.clone(),
                seen_cwd: Rc::clone(&self.seen_cwd),
                seen_env: Rc::clone(&self.seen_env),
                skip_bep: self.skip_bep,
            };
        }
        let staged = self.staged_artifacts();
        for entry in &staged {
            let (artifact, bytes) = (&entry.0, &entry.1);
            std::fs::write(artifact, bytes).expect("artifact");
        }
        let mut lines = Vec::new();
        if staged.is_empty() {
            lines.push(
                serde_json::json!({
                    "id": {"targetCompleted": {"label": "//test:corpus"}},
                    "completed": {"success": !self.fail_target, "outputGroup": [{"name": "dx_results", "fileSets": []}]},
                })
                .to_string(),
            );
        }
        for (index, ((artifact, _), label)) in staged.iter().zip(self.results.keys()).enumerate() {
            let id = index.to_string();
            lines.push(
                serde_json::json!({
                    "id": {"namedSet": {"id": id}},
                    "namedSetOfFiles": {"files": [
                        {"uri": format!("file://{}", artifact.to_string_lossy())}
                    ]},
                })
                .to_string(),
            );
            lines.push(
                serde_json::json!({
                    "id": {"targetCompleted": {"label": label}},
                    "completed": {
                        "success": !self.fail_target && !self.failed_labels.contains(label),
                        "outputGroup": [{"name": "dx_results", "fileSets": [{"id": id}]}],
                    },
                })
                .to_string(),
            );
        }
        if !self.unterminated_bep {
            lines.push(self.last_event());
        }
        FakeRunner {
            app_code: self.app_code,
            app_signal: self.app_signal,
            bep: encode_bep(&lines.join("\n")).expect("fake build events"),
            build_argv: Rc::clone(&self.build_argv),
            code: if self.signalled {
                None
            } else {
                Some(self.bazel_code)
            },
            free_disk_bytes: self.free_disk_bytes,
            generate_code: self.generate_code,
            intended: self.intended.clone(),
            io_error: self.io_error,
            launch_codes: self.launch_codes.clone(),
            patch: self.patch.clone(),
            pinned_tools: self.pinned_tools.clone(),
            recorded_lock: self.recorded_lock.clone(),
            seen_cwd: Rc::clone(&self.seen_cwd),
            seen_env: Rc::clone(&self.seen_env),
            skip_bep: self.skip_bep,
        }
    }

    pub(crate) fn staged_artifacts(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut staged = Vec::new();
        for (label, bytes) in &self.results {
            let safe = label.replace(['/', ':'], "_");
            staged.push((self.temp.join(format!("{safe}.pb")), bytes.clone()));
        }
        staged
    }

    pub(crate) fn valid_result(
        &self,
        initial: Vec<proto::Diagnostic>,
        replacements: Vec<proto::FileEdits>,
    ) -> Vec<u8> {
        quality::valid_result(&self.workspace, initial, replacements)
    }

    pub(crate) fn write_source(&self, path: &str, text: &str) {
        quality::write_source(&self.workspace, path, text);
    }
}

#[derive(Debug)]
pub(crate) struct ProbeRun {
    pub argv: Vec<Vec<String>>,
    pub code: i32,
    pub out: String,
}

struct ArgvProbe {
    codes: Vec<Option<i32>>,
    free_disk_bytes: Option<u64>,
    seen: Rc<RefCell<Vec<Vec<String>>>>,
    #[expect(clippy::type_complexity, reason = "the type is spelled out once")]
    seen_env: Rc<RefCell<Vec<Vec<(String, String)>>>>,
}

impl Runner for ArgvProbe {
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        self.free_disk_bytes
    }

    fn run(&self, argv: &[String], _cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let launch = self.seen.borrow().len();
        let last = self.codes.len().saturating_sub(1);
        self.seen.borrow_mut().push(argv.to_vec());
        self.seen_env.borrow_mut().push(
            env.iter()
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        );
        Ok(ChildStatus::new(self.codes[launch.min(last)], None))
    }
}

pub(crate) struct FakeRunner {
    pub app_code: Option<i32>,
    pub app_signal: Option<i32>,
    pub bep: Vec<u8>,
    pub build_argv: Rc<RefCell<Vec<Vec<String>>>>,
    pub code: Option<i32>,
    pub free_disk_bytes: Option<u64>,
    pub generate_code: Option<i32>,
    pub intended: Option<Vec<u8>>,
    pub io_error: bool,
    pub launch_codes: Vec<i32>,
    pub patch: Option<Vec<u8>>,
    pub pinned_tools: BTreeMap<String, dx_process::PinnedVar>,
    pub recorded_lock: Option<Vec<u8>>,
    pub seen_cwd: Rc<RefCell<Vec<PathBuf>>>,
    #[expect(clippy::type_complexity, reason = "the type is spelled out once")]
    pub seen_env: Rc<RefCell<Vec<Vec<(String, String)>>>>,
    pub skip_bep: bool,
}

impl Runner for FakeRunner {
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        self.free_disk_bytes
    }

    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        self.pinned_tools
            .get(var)
            .cloned()
            .unwrap_or(dx_process::PinnedVar::Unset)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        if self.io_error {
            return Err(io::Error::other("fake launch failure"));
        }
        let launch = self.build_argv.borrow().len();
        self.build_argv.borrow_mut().push(argv.to_vec());
        self.seen_cwd.borrow_mut().push(cwd.to_path_buf());
        self.seen_env.borrow_mut().push(
            env.iter()
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        );
        if !self.skip_bep
            && let Some(bep) = argv
                .iter()
                .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            std::fs::write(bep, &self.bep)?;
        }
        if let (Some(payload), Some(path)) = (
            self.patch.as_ref(),
            argv.iter().find_map(|arg| arg.strip_prefix("-patch=")),
        ) {
            std::fs::write(path, payload)?;
        }
        if let Some(path) = env
            .iter()
            .find_map(|&(key, value)| (key == GENERATE_ENV_INTENDED).then_some(value))
        {
            if let Some(witness) = self.intended.as_ref() {
                std::fs::write(path, witness)?;
            }
            if let Some(code) = self.generate_code {
                return Ok(ChildStatus::exited(code));
            }
        }
        if let Some(lock) = self.recorded_lock.as_ref()
            && bazel_subcommand(argv) == Some("mod")
            && let Some(mode) = argv
                .iter()
                .find_map(|arg| arg.strip_prefix("--lockfile_mode="))
        {
            let path = cwd.join("MODULE.bazel.lock");
            if mode == "update" {
                std::fs::write(&path, lock)?;
                return Ok(ChildStatus::exited(0));
            }
            let current = std::fs::read(&path)? == *lock;
            return Ok(ChildStatus::exited(if current { 0 } else { 37 }));
        }
        if bazel_subcommand(argv) == Some("run")
            || argv.first().map(String::as_str) != Some(dx_process_core::launcher_argv0())
        {
            if let Some(signo) = self.app_signal {
                return Ok(ChildStatus::signalled(Some(signo)));
            }
            if let Some(code) = self.app_code {
                return Ok(ChildStatus::exited(code));
            }
        }
        let code = match self.launch_codes.last() {
            Some(last) => Some(*self.launch_codes.get(launch).unwrap_or(last)),
            None => self.code,
        };
        Ok(ChildStatus::new(code, None))
    }
}

pub(crate) struct ManagedStageFixture {
    pub _artifacts_guard: tempfile::TempDir,
    pub first: PathBuf,
    pub second: PathBuf,
    pub workspace_guard: tempfile::TempDir,
}

impl ManagedStageFixture {
    pub(crate) fn workspace(&self) -> &Path {
        self.workspace_guard.path()
    }
}

pub(crate) struct AspectRunner<R> {
    pub builds: RefCell<Vec<Vec<String>>>,
    pub events: Vec<(Option<&'static str>, String)>,
    pub inner: R,
}

impl<R: Runner> Runner for AspectRunner<R> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let aspects = argv.iter().find_map(|arg| arg.strip_prefix("--aspects="));
        let Some(aspects_2) = aspects else {
            return self.inner.run(argv, cwd, env);
        };
        self.builds.borrow_mut().push(argv.to_vec());
        let passed: BTreeSet<String> = aspects_2
            .split(',')
            .map(|label| {
                plan::bundle_event_key(label)
                    .unwrap_or_else(|| dx_bep::aspect_key(label).to_owned())
            })
            .collect();
        let scope = build_labels(argv);
        let built = |line: &str| {
            let event: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
            let label = ["targetCompleted", "actionCompleted"]
                .iter()
                .find_map(|kind| event["id"][kind]["label"].as_str());
            scope.is_empty()
                || label.is_none_or(|wanted| {
                    scope.iter().any(|arg| {
                        dx_bep::target_key(arg)
                            .is_none_or(|key| Some(key) == dx_bep::target_key(wanted))
                    })
                })
        };
        let mut lines = Vec::new();
        let mut failed = false;
        for &(owner, ref line) in &self.events {
            if owner.is_none_or(|name| passed.contains(dx_bep::aspect_key(name))) && built(line) {
                failed |= line.contains(r#""success":false"#);
                lines.push(line.clone());
            }
        }
        lines.push(LAST_EVENT.to_owned());
        if let Some(bep) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            std::fs::write(bep, encode_bep(&lines.join("\n"))?)?;
        }
        Ok(ChildStatus::exited(i32::from(failed)))
    }
}

pub(crate) fn encode_bep(lines: &str) -> io::Result<Vec<u8>> {
    dx_bep_testing::encode_stream(lines).map_err(io::Error::other)
}

/// `bytes` as octal `printf` escapes, so a fake `/bin/sh` Bazel writes a binary event file with
/// builtins alone.
#[cfg(unix)]
pub(crate) fn printf_octal(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().saturating_mul(4));
    for byte in bytes {
        text.push('\\');
        for shift in [6u8, 3u8, 0u8] {
            text.push(char::from(b'0' | ((byte >> shift) & 7u8)));
        }
    }
    text
}

/// The frame of `event` without its last byte, as Bazel leaves a stream it stopped mid-event.
pub(crate) fn cut_off_bep(event: &str) -> Vec<u8> {
    let mut frame = encode_bep(event).expect("event");
    let _cut = frame.pop();
    frame
}

pub(crate) fn temp_dir(prefix: &str) -> tempfile::TempDir {
    dx_test_scratch::scratch(&format!("dx-exec-test-{prefix}-")).unwrap()
}

pub(crate) fn expect_args_contain<S>(argv: &[S], wanted: &[&str])
where
    S: AsRef<str>,
{
    let missing: Vec<&str> = wanted
        .iter()
        .copied()
        .filter(|want| !argv.iter().any(|arg| arg.as_ref() == *want))
        .collect();
    assert!(
        missing.is_empty(),
        "argv lacks {missing:?}: {}",
        argv.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(" ")
    );
}

fn bazel_subcommand(argv: &[String]) -> Option<&str> {
    argv.iter()
        .skip(1)
        .map(String::as_str)
        .find(|word| !word.starts_with('-'))
}

pub(crate) fn intended_witness(mode: &str, complete: bool, files: &str, ignored: &str) -> Vec<u8> {
    let result = if files.trim().is_empty() {
        "clean"
    } else {
        "diff_found"
    };
    intended_witness_with_result(mode, result, complete, files, ignored)
}

pub(crate) fn intended_witness_failed(mode: &str, errors: &str) -> Vec<u8> {
    let errors_value: Vec<serde_json::Value> =
        serde_json::from_str(&format!("[{errors}]")).expect("errors JSON");
    serde_json::to_vec(&serde_json::json!({
        "mode": mode,
        "result": "failed",
        "scopes": [{"value": "//...", "results_complete": false}],
        "errors": errors_value,
    }))
    .expect("witness JSON")
}

pub(crate) fn intended_witness_with_result(
    mode: &str,
    result: &str,
    complete: bool,
    files: &str,
    ignored: &str,
) -> Vec<u8> {
    let files_value: Vec<serde_json::Value> = if files.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(&format!("[{files}]")).expect("files JSON")
    };
    let ignored_value: Vec<serde_json::Value> = if ignored.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(&format!("[{ignored}]")).expect("ignored JSON")
    };
    serde_json::to_vec(&serde_json::json!({
        "mode": mode,
        "result": result,
        "scopes": [{"value": "//...", "results_complete": complete}],
        "files": files_value,
        "ignored_imports": ignored_value,
    }))
    .expect("witness JSON")
}

pub(crate) fn intended_modify(path: &str, original: &[u8], candidate: &[u8]) -> String {
    serde_json::json!({
        "path": path,
        "scope_index": 0i32,
        "original_content": STANDARD.encode(original),
        "edits": [{
            "start_byte": 0i32,
            "end_byte": original.len(),
            "replacement": STANDARD.encode(candidate),
        }],
    })
    .to_string()
}

pub(crate) fn intended_create(path: &str, content: &[u8]) -> String {
    serde_json::json!({
        "path": path,
        "scope_index": 0i32,
        "create_content": STANDARD.encode(content),
    })
    .to_string()
}

pub(crate) fn intended_ignored(path: &str, language: &str, import: &str) -> String {
    serde_json::json!({
        "path": path,
        "language": language,
        "import": import,
        "scope_index": 0i32,
    })
    .to_string()
}

pub(crate) fn write_bep_artifact(harness: &Harness, name: &str, bytes: &[u8]) -> String {
    let path = harness.temp.join(name);
    std::fs::write(&path, bytes).expect("artifact");
    format!("file://{}", path.display())
}

pub(crate) fn write_manifest_sources(harness: &Harness, manifest: &str) {
    for path in manifest.lines().filter_map(|line| {
        line.strip_prefix("prod source ")
            .or_else(|| line.strip_prefix("test source "))
    }) {
        let file = harness.workspace.join(path);
        if file.exists() {
            continue;
        }
        std::fs::create_dir_all(file.parent().expect("parent")).expect("source dir");
        std::fs::write(file, "x\n".repeat(5)).expect("source");
    }
}

pub(crate) fn build_metrics_line(
    created: u64,
    executed_raw: u64,
    disk: u64,
    remote: u64,
    local: u64,
) -> String {
    serde_json::json!({
        "id": {"buildMetrics": {}},
        "buildMetrics": {"actionSummary": {
            "actionsCreated": created.to_string(),
            "actionsExecuted": executed_raw.to_string(),
            "runnerCount": [
                {"name": "total", "count": executed_raw},
                {"name": "disk cache hit", "count": disk, "execKind": "Remote"},
                {"name": "remote cache hit", "count": remote, "execKind": "Remote"},
                {"name": "linux-sandbox", "count": executed_raw.saturating_sub(disk).saturating_sub(remote), "execKind": "Local"},
            ],
            "actionCacheStatistics": {"hits": local},
        }},
        "lastMessage": true,
    })
    .to_string()
}

pub(crate) fn finished_actions(out: &str) -> Option<serde_json::Value> {
    out.lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["event"] == "command_finished")
        .and_then(|event| event.get("actions").cloned())
}

pub(crate) fn test_result_line(label: &str, entries: &[(String, String)]) -> String {
    test_result_identity_line(label, 1, 1, 1, entries)
}

pub(crate) fn test_result_identity_line(
    label: &str,
    run: u32,
    shard: u32,
    attempt: u32,
    entries: &[(String, String)],
) -> String {
    let outputs: Vec<serde_json::Value> = entries
        .iter()
        .map(|entry| serde_json::json!({"name": entry.0, "uri": entry.1}))
        .collect();
    serde_json::json!({
        "id": {"testResult": {"label": label, "run": run, "shard": shard, "attempt": attempt}},
        "testResult": {"status": "PASSED", "testActionOutput": outputs},
    })
    .to_string()
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a distinct input"
)]
pub(crate) fn test_result_full_line(
    label: &str,
    run: u32,
    shard: u32,
    attempt: u32,
    status: &str,
    configuration: Option<&str>,
    cached: Option<bool>,
    duration_millis: Option<u64>,
    entries: &[(String, String)],
) -> String {
    let outputs: Vec<serde_json::Value> = entries
        .iter()
        .map(|entry| serde_json::json!({"name": entry.0, "uri": entry.1}))
        .collect();
    let mut id =
        serde_json::json!({"label": label, "run": run, "shard": shard, "attempt": attempt});
    if let Some(config_id) = configuration {
        id["configuration"] = serde_json::json!({"id": config_id});
    }
    let mut body = serde_json::json!({"status": status, "testActionOutput": outputs});
    if let Some(is_cached) = cached {
        body["cachedLocally"] = serde_json::json!(is_cached);
    }
    if let Some(duration) = duration_millis {
        body["testAttemptDurationMillis"] = serde_json::json!(duration);
    }
    serde_json::json!({"id": {"testResult": id}, "testResult": body}).to_string()
}

pub(crate) fn test_summary_line(label: &str, shard_count: u32) -> String {
    serde_json::json!({
        "id": {"testSummary": {"label": label}},
        "testSummary": {"overallStatus": "PASSED", "shardCount": shard_count},
    })
    .to_string()
}

pub(crate) fn test_flaky_summary_line(label: &str) -> String {
    serde_json::json!({
        "id": {"testSummary": {"label": label}},
        "testSummary": {"overallStatus": "FLAKY", "attemptCount": 2i32},
    })
    .to_string()
}

pub(crate) fn coverage_minimums(harness: &Harness, table: &str) {
    harness.write_source(
        "dx.toml",
        &format!("schema_version = 1\n[coverage]\n{table}\n"),
    );
}

pub(crate) fn coverage_harness(name: &str, tracefile: &[u8]) -> Harness {
    let harness = Harness::new(name);
    let uri = write_bep_artifact(&harness, "coverage.dat", tracefile);
    Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.lcov"), uri)],
        )]),
        ..harness
    }
}

pub(crate) fn generate_witness(workspace_text: &str, name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", workspace_text);
    harness.intended = Some(intended_witness(
        "default",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        "",
    ));
    harness
}

pub(crate) fn commit_clean_pair(harness: &Harness, env: char, gen_id: char) -> String {
    let pair = SetupPair {
        environment: GenerationId::new(&env.to_string().repeat(64)).expect("environment digest"),
        generated: GenerationId::new(&gen_id.to_string().repeat(64)).expect("generated digest"),
    };
    let _committed = commit_pair(&harness.workspace, &pair).expect("commit pair");
    for (dir, tag) in [(ENVIRONMENTS_DIR_NAME, env), (GENERATED_DIR_NAME, gen_id)] {
        std::fs::create_dir_all(
            state::local_dir(&harness.workspace)
                .join(dir)
                .join(tag.to_string().repeat(64)),
        )
        .expect("generation dir");
    }
    setup_hex(&pair)
}

pub(crate) fn managed_shard_bep(shard: &Path, group: &str) -> Vec<String> {
    vec![
        serde_json::json!({
            "id": {"namedSet": {"id": "0"}},
            "namedSetOfFiles": {"files": [{"uri": format!("file://{}", shard.to_string_lossy())}]},
        })
        .to_string(),
        serde_json::json!({
            "id": {"targetCompleted": {"label": "//a:one"}},
            "completed": {
                "success": true,
                "outputGroup": [{"name": group, "fileSets": [{"id": "0"}]}],
            },
        })
        .to_string(),
    ]
}

pub(crate) fn managed_stage_fixture(name: &str) -> ManagedStageFixture {
    let workspace_guard = temp_dir(&format!("{name}-ws"));
    let artifacts_guard = temp_dir(&format!("{name}-artifacts"));
    let first = artifacts_guard.path().join("first.txt");
    let second = artifacts_guard.path().join("second.txt");
    std::fs::write(&first, "first").expect("artifact");
    std::fs::write(&second, "second").expect("artifact");
    ManagedStageFixture {
        _artifacts_guard: artifacts_guard,
        first,
        second,
        workspace_guard,
    }
}

pub(crate) fn codegen_entry(logical: &str, artifact: &Path) -> dx_codegen::ProjectionEntry {
    dx_codegen::ProjectionEntry {
        artifact: artifact.to_string_lossy().into_owned(),
        import_root: String::new(),
        logical_path: logical.to_owned(),
        namespace: String::new(),
        replaces: String::new(),
    }
}

pub(crate) fn codegen_replacement_entry(
    logical: &str,
    artifact: &Path,
) -> dx_codegen::ProjectionEntry {
    dx_codegen::ProjectionEntry {
        artifact: artifact.to_string_lossy().into_owned(),
        import_root: String::new(),
        logical_path: logical.to_owned(),
        namespace: String::new(),
        replaces: logical.to_owned(),
    }
}

pub(crate) fn env_entry(key: &str, value: &str, artifact: &Path) -> dx_env_plan::ProjectionEntry {
    dx_env_plan::ProjectionEntry {
        artifact: artifact.to_string_lossy().into_owned(),
        key: key.to_owned(),
        value: value.to_owned(),
    }
}

#[cfg(unix)]
pub(crate) fn set_mode(path: &Path, mode: u32) {
    let mut permissions = std::fs::metadata(path)
        .expect("mode metadata")
        .permissions();
    PermissionsExt::set_mode(&mut permissions, mode);
    std::fs::set_permissions(path, permissions).expect("set mode");
}

pub(crate) fn umbrella_clean(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.query.stand_sources(0, &["//src:a.py"]);
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    harness.intended = Some(intended_witness("check", true, "", ""));
    harness
}

pub(crate) fn umbrella_findings(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.query.stand_sources(0, &["//src:a.py"]);
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(
            vec![Harness::diagnostic("unused", true)],
            vec![harness.replacement(b"y")],
        ),
    ));
    harness
}

pub(crate) fn two_file_replacements(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("src/a.py", "x = 1\n");
    harness.write_source("src/b.py", "a = 1\n");
    let changes = vec![
        harness.replacement_in("src/a.py", b"y"),
        harness.replacement_in("src/b.py", b"b"),
    ];
    let result = harness.paths_result(&["src/a.py", "src/b.py"], changes);
    drop(harness.results.insert("//test:corpus".to_owned(), result));
    harness
}

pub(crate) fn unused_build_dep(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source(
        "p/BUILD.bazel",
        "rust_library(\n    name = \"unused_dep\",\n    deps = [\n        \":clean\",\n        \":used\",\n    ],\n)\n",
    );
    let mut diagnostic = Harness::diagnostic("unused_crate_dependencies", false);
    diagnostic.path = String::new();
    diagnostic.start_byte = None;
    diagnostic.end_byte = None;
    diagnostic.build_dep = Some(proto::BuildDep {
        package: "p".to_owned(),
        target: "unused_dep".to_owned(),
        dependency: "clean".to_owned(),
        ..Default::default()
    });
    let result = harness.result_full(vec![diagnostic.clone()], vec![diagnostic], vec![], vec![]);
    drop(harness.results.insert("//test:corpus".to_owned(), result));
    harness
}

pub(crate) fn stderr_file(harness: &Harness, name: &str, text: &str) -> String {
    let dir = harness.temp.join("stderr");
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join(name);
    std::fs::write(&path, text).expect("stderr");
    format!("file://{}", path.to_string_lossy())
}

pub(crate) fn failed_action(
    label: &str,
    config: &str,
    mnemonic: &str,
    output: &str,
    uri: &str,
) -> String {
    serde_json::json!({
        "id": {"actionCompleted": {
            "primaryOutput": output,
            "label": label,
            "configuration": {"id": config},
        }},
        "action": {
            "success": false,
            "type": mnemonic,
            "exitCode": 1i32,
            "stderr": {"name": "stderr", "uri": uri},
            "label": label,
            "configuration": {"id": config},
            "failureDetail": {
                "message": "Rustc failed: exec env - SECRET_TOKEN=hunter2 /bin/rustc",
                "spawn": {"code": "NON_ZERO_EXIT"},
            },
        },
    })
    .to_string()
}

#[cfg(unix)]
pub(crate) fn reader_gone(writer: &io::PipeWriter, wait: Duration) -> bool {
    fd::wait_readable(writer, wait).expect("poll")
}

#[cfg(unix)]
pub(crate) fn hang_up(reader: io::PipeReader, writer: &io::PipeWriter) {
    drop(reader);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !reader_gone(writer, Duration::from_secs(1)) {
        assert!(Instant::now() < deadline, "pipe reader still held");
    }
}

#[cfg(unix)]
pub(crate) fn closed_pipe() -> io::PipeWriter {
    let (reader, writer) = io::pipe().expect("pipe");
    hang_up(reader, &writer);
    writer
}

#[cfg(windows)]
pub(crate) fn closed_pipe() -> io::PipeWriter {
    let (reader, writer) = io::pipe().expect("pipe");
    drop(reader);
    writer
}

pub(crate) fn quiet_proc(harness: &Harness) -> PathBuf {
    let proc_root = harness.workspace.join("quiet-proc");
    std::fs::create_dir_all(&proc_root).expect("empty process table");
    proc_root
}

pub(crate) fn build_labels(argv: &[String]) -> Vec<String> {
    argv.iter()
        .filter(|arg| !arg.starts_with('-') && arg.contains("//"))
        .cloned()
        .collect()
}

pub(crate) fn aspect_events(
    harness: &Harness,
    aspect: &'static str,
    finding: &str,
    success: bool,
) -> Vec<(Option<&'static str>, String)> {
    target_aspect_events(harness, "//test:corpus", aspect, finding, success)
}

pub(crate) fn target_aspect_events(
    harness: &Harness,
    label: &str,
    aspect: &'static str,
    finding: &str,
    success: bool,
) -> Vec<(Option<&'static str>, String)> {
    let tool = dx_bep::aspect_key(aspect)
        .rsplit('%')
        .next()
        .expect("aspect name");
    let slug: String = label
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    let name = format!("{tool}{slug}");
    let name_2 = name.as_str();
    let result = if finding.is_empty() {
        harness.valid_result(vec![], vec![])
    } else {
        harness.valid_result(vec![Harness::diagnostic(finding, false)], vec![])
    };
    let result_uri = write_bep_artifact(harness, &format!("{name_2}.pb"), &result);
    let note = format!("{tool}-tool: skipped, not pinned for this platform\n");
    let skip_uri = write_bep_artifact(harness, &format!("{name_2}.skip"), note.as_bytes());
    let set = |id: String, uri: &str| {
        serde_json::json!({"id": {"namedSet": {"id": id}}, "namedSetOfFiles": {"files": [{"uri": uri}]}})
            .to_string()
    };
    let completed = serde_json::json!({
        "id": {"targetCompleted": {"label": label, "aspect": aspect}},
        "completed": {"success": success, "outputGroup": [
            {"name": "dx_results", "fileSets": [{"id": format!("{name_2}-r")}]},
            {"name": "dx_skips", "fileSets": [{"id": format!("{name_2}-s")}]},
        ]},
    })
    .to_string();
    let mut events = vec![
        set(format!("{name_2}-r"), &result_uri),
        set(format!("{name_2}-s"), &skip_uri),
        completed,
    ];
    if !success {
        let stderr = stderr_file(harness, name_2, "error: the tool failed\n");
        events.push(failed_action(
            label,
            "c1",
            "Lint",
            "out/corpus.lint",
            &stderr,
        ));
    }
    events
        .into_iter()
        .map(|line| (Some(aspect), line))
        .collect()
}

pub(crate) fn failed_target(label: &str, aspect: &str) -> String {
    serde_json::json!({
        "id": {"targetCompleted": {"label": label, "aspect": aspect}},
        "completed": {"success": false},
    })
    .to_string()
}
