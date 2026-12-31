extern crate alloc;

mod delivery_sink;

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use core::cell::{Cell, RefCell};
use core::marker::PhantomData;
#[cfg(unix)]
use core::time::Duration;
pub use delivery_sink::{Fault, Sink};
pub use dx_adopt::SourceTree;
use dx_exec_core::common::{ActionTally, Env};
use dx_exec_quality_testing as quality;
pub use dx_exec_quality_testing::{LAST_EVENT, failing_writes};
#[cfg(unix)]
use dx_os_sys::fd;
use dx_path::pattern::pattern_covers;
use dx_path::state;
use dx_plan::args;
use dx_plan::args::Invocation;
use dx_plan::args::help;
use dx_plan::plan;
use dx_plan::plan::{GENERATE_ENV_INTENDED, GENERATE_ENV_MODE};
use dx_plan::resolve::{QueryResult, QueryRunner, RepositoryOptionsQuery};
use dx_process::{ChildStatus, Runner};
use dx_setup::{
    ENVIRONMENTS_DIR_NAME, GENERATED_DIR_NAME, GenerationId, SetupPair, commit_pair, setup_hex,
};
use dx_testing::cli;
pub use dx_testing::cli::{
    applied_change, change_effects, dx_notes, event, event_codes, event_kinds, events_of_kind,
    finished_event, generated_files, graph_rule, graph_rule_of_kind, json_events, next_steps,
    patch_paths, plan_summaries, refused_change, stderr_diagnostics,
};
use quality_result::proto;
use quality_result::proto::FileSnapshot;
use std::ffi::OsString;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process;

#[must_use]
pub fn runs_git(argv: &[String]) -> bool {
    argv.first()
        .is_some_and(|program| Path::new(program).file_stem() == Some("git".as_ref()))
}

#[must_use]
pub fn invocation(words: &[&str]) -> Invocation {
    args::parse(&cli::strings(words)).expect("parse")
}

pub const TEST_AUDIT_TODAY: &str = "2026-01-15";
pub const RENDERED_E0308: &str =
    "\u{1b}[0m\u{1b}[1m\u{1b}[38;5;9merror[E0308]\u{1b}[0m\u{1b}[1m: mismatched types\u{1b}[0m
\u{1b}[0m \u{1b}[0m\u{1b}[1m\u{1b}[38;5;12m--> \u{1b}[0mapp/src/main.rs:4:26
\u{1b}[0m  \u{1b}[0m\u{1b}[1m\u{1b}[38;5;12m|\u{1b}[0m
\u{1b}[0m4\u{1b}[0m \u{1b}[0m\u{1b}[1m\u{1b}[38;5;12m|\u{1b}[0m fn _dx_broken() -> u32 { \"x\" }
\u{1b}[0m \u{1b}[0m\u{1b}[1m\u{1b}[38;5;12m|\u{1b}[0m                    \u{1b}[1m\u{1b}[38;5;9m^^^\u{1b}[0m expected `u32`, found `&str`

\u{1b}[0m\u{1b}[1m\u{1b}[38;5;9merror\u{1b}[0m\u{1b}[1m: aborting due to 1 previous error\u{1b}[0m
";
const CORPUS: &str = "//test:corpus";
pub const CHECK_KINDS: [&str; 3] = ["format", "lint", "typecheck"];

pub type SeenEnv = Rc<RefCell<Vec<Vec<(String, String)>>>>;

pub trait Cli {
    fn execute(invocation: &Invocation, env: Env<'_>) -> i32;
    #[must_use]
    #[inline]
    fn source_tree(_invocation: &Invocation, workspace: &Path) -> SourceTree {
        SourceTree::changing(workspace)
    }
}

#[derive(Debug)]
pub struct Harness<C> {
    pub temp_guard: dx_test_scratch::TempDir,
    pub workspace_guard: dx_test_scratch::TempDir,
    pub actions: ActionTally,
    pub app_code: Option<i32>,
    pub app_signal: Option<i32>,
    pub audit_today: Option<String>,
    pub bazel_code: i32,
    pub bep_tail: Vec<u8>,
    pub build_argv: Rc<RefCell<Vec<Vec<String>>>>,
    pub build_metrics: Option<String>,
    pub cli: PhantomData<C>,
    pub cwd: PathBuf,
    pub edit_commit_json: Option<String>,
    pub fail_target: bool,
    pub failed_labels: Vec<String>,
    pub free_disk_bytes: Option<u64>,
    pub generate_code: Option<i32>,
    pub intended: Option<Vec<u8>>,
    pub io_error: bool,
    pub launch_codes: Vec<i32>,
    pub lock_warnings: Option<String>,
    pub patch: Option<Vec<u8>>,
    pub pinned_tools: BTreeMap<String, dx_process::PinnedVar>,
    pub proc_root: PathBuf,
    pub query: ScriptQuery,
    pub raw_bep: Option<Vec<String>>,
    pub recorded_lock: Option<Vec<u8>>,
    pub results: BTreeMap<String, Vec<u8>>,
    pub seen_cwd: Rc<RefCell<Vec<PathBuf>>>,
    pub seen_env: SeenEnv,
    pub signalled: bool,
    pub skip_bep: bool,
    pub tool_version: Option<String>,
    pub temp: PathBuf,
    pub tree: SourceTree,
    pub unterminated_bep: bool,
    pub workspace: PathBuf,
}

#[derive(Debug, Default)]
pub struct ScriptQuery {
    pub calls: RefCell<Vec<Vec<String>>>,
    pub cannot_start: Cell<bool>,
    pub checkout_git_outputs: RefCell<Vec<QueryResult>>,
    pub expressions: RefCell<Vec<String>>,
    pub free_disk_bytes: Cell<Option<u64>>,
    pub git_calls: RefCell<Vec<Vec<String>>>,
    pub git_outputs: RefCell<Vec<QueryResult>>,
    pub images_outputs: RefCell<Vec<QueryResult>>,
    pub info: RefCell<Option<QueryResult>>,
    pub info_calls: RefCell<Vec<Vec<String>>>,
    pub output_base: PathBuf,
    pub outputs: RefCell<Vec<QueryResult>>,
    pub repo_definitions: RefCell<BTreeMap<String, String>>,
    pub repo_mapping: RefCell<BTreeMap<String, String>>,
    pub rules: RefCell<Vec<u8>>,
    pub standing_inputs: RefCell<BTreeMap<String, Vec<String>>>,
    pub standing_rules: RefCell<Option<QueryResult>>,
    pub standing_sources: RefCell<Option<QueryResult>>,
    pub targets: RefCell<Option<String>>,
    pub test_support_expressions: RefCell<Vec<String>>,
    pub test_support_outputs: RefCell<Vec<QueryResult>>,
}

impl ScriptQuery {
    pub fn script_checkout_git(&self, code: i32, stdout: &str) {
        self.checkout_git_outputs.borrow_mut().push(QueryResult {
            code: Some(code),
            stderr: Vec::new(),
            stdout: stdout.as_bytes().to_vec(),
        });
    }

    pub fn script_failure(&self, code: i32, stderr: &str) {
        self.outputs.borrow_mut().push(QueryResult {
            code: Some(code),
            stderr: stderr.as_bytes().to_vec(),
            stdout: Vec::new(),
        });
    }

    pub fn script_git(&self, code: i32, stdout: &str) {
        self.git_outputs.borrow_mut().push(QueryResult {
            code: Some(code),
            stderr: Vec::new(),
            stdout: stdout.as_bytes().to_vec(),
        });
    }

    pub fn script_graph(&self, rules: &[String]) {
        self.script_stdout(&cli::graph_stdout(rules));
    }

    pub fn script_images(&self, stdout: &str) {
        self.images_outputs.borrow_mut().push(QueryResult {
            code: Some(0i32),
            stderr: Vec::new(),
            stdout: stdout.as_bytes().to_vec(),
        });
    }

    pub fn script_info(&self, output: &str) {
        drop(self.info.replace(Some(QueryResult {
            code: Some(0i32),
            stderr: Vec::new(),
            stdout: output.as_bytes().to_vec(),
        })));
    }

    pub fn script_stdout(&self, owners: &str) {
        self.outputs.borrow_mut().push(QueryResult {
            code: Some(0i32),
            stderr: Vec::new(),
            stdout: owners.as_bytes().to_vec(),
        });
    }

    pub fn stand_targets(&self, labels: Option<&str>) {
        *self.targets.borrow_mut() = labels.map(str::to_owned);
    }

    pub fn script_test_support(&self, stdout: &str) {
        self.test_support_outputs.borrow_mut().push(QueryResult {
            code: Some(0i32),
            stderr: Vec::new(),
            stdout: stdout.as_bytes().to_vec(),
        });
    }

    pub fn stand_inputs(&self, target: &str, inputs: &[&str]) {
        let labels = inputs.iter().map(|input| (*input).to_owned()).collect();
        drop(
            self.standing_inputs
                .borrow_mut()
                .insert(target.to_owned(), labels),
        );
    }

    pub fn stand_checks(&self, owners: &[&str]) {
        *self.rules.borrow_mut() = owners
            .iter()
            .flat_map(|owner| owner_rules(owner, &[], &CHECK_KINDS, false))
            .collect::<Vec<_>>()
            .join("\n")
            .into_bytes();
    }

    pub fn stand_checked(&self, labels: &[&str]) {
        *self.rules.borrow_mut() = checked_files(labels);
    }

    pub fn stand_rules(&self, code: i32, rules: &[String]) {
        *self.standing_rules.borrow_mut() = Some(QueryResult {
            code: Some(code),
            stderr: Vec::new(),
            stdout: cli::graph_stdout(rules).into_bytes(),
        });
    }

    pub fn stand_repo_mapping(&self, entries: &[(&str, &str)]) {
        *self.repo_mapping.borrow_mut() = entries
            .iter()
            .map(|entry| (entry.0.to_owned(), entry.1.to_owned()))
            .collect();
    }

    pub fn stand_repo_definition(&self, canonical: &str, attributes: &serde_json::Value) {
        let definition = serde_json::json!({"canonicalName": canonical, "attribute": attributes});
        let _previous = self
            .repo_definitions
            .borrow_mut()
            .insert(format!("@@{canonical}"), definition.to_string());
    }

    pub fn stand_records(&self, code: i32, records: &[String]) {
        *self.standing_sources.borrow_mut() = Some(QueryResult {
            code: Some(code),
            stderr: Vec::new(),
            stdout: records.join("\n").into_bytes(),
        });
    }

    pub fn stand_sources(&self, code: i32, labels: &[&str]) {
        let records: Vec<String> = labels
            .iter()
            .map(|name| {
                serde_json::json!({"type": "SOURCE_FILE", "sourceFile": {"name": name}}).to_string()
            })
            .collect();
        self.stand_records(code, &records);
    }
}

fn checked_files(labels: &[&str]) -> Vec<u8> {
    owner_rules(CORPUS, labels, &CHECK_KINDS, false)
        .join("\n")
        .into_bytes()
}

impl QueryRunner for ScriptQuery {
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        self.free_disk_bytes.get()
    }

    fn run_info(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.info_calls.borrow_mut().push(argv.to_vec());
        let stdout = if argv.last().is_some_and(|key| key == "output_base") {
            self.output_base.display().to_string().into_bytes()
        } else {
            Vec::new()
        };
        Ok(self.info.borrow().clone().unwrap_or(QueryResult {
            code: Some(0),
            stderr: Vec::new(),
            stdout,
        }))
    }

    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        if runs_git(argv)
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
                let answer = |stdout: &[u8]| {
                    Ok(QueryResult {
                        code: Some(0i32),
                        stderr: Vec::new(),
                        stdout: stdout.to_vec(),
                    })
                };
                if argv.iter().any(|arg| arg == "--is-inside-work-tree") {
                    return answer(b"false\n");
                }
                if argv.iter().any(|arg| arg == "--cached") {
                    return answer(b"");
                }
                return Err(io::Error::other("unscripted checkout query"));
            }
            return Ok(outputs.remove(0));
        }
        if runs_git(argv) {
            self.git_calls.borrow_mut().push(argv.to_vec());
            let mut outputs = self.git_outputs.borrow_mut();
            if outputs.is_empty() {
                return Err(io::Error::other("unscripted git query"));
            }
            return Ok(outputs.remove(0));
        }
        if argv.iter().any(|arg| arg == "--output=label")
            && argv.last().is_some_and(|arg| arg == "//...")
        {
            let targets = self.targets.borrow();
            return Ok(QueryResult {
                code: Some(i32::from(targets.is_none())),
                stderr: Vec::new(),
                stdout: targets.clone().unwrap_or_default().into_bytes(),
            });
        }
        let expression = match argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--query_file="))
        {
            Some(path) => std::fs::read_to_string(path)?,
            None => argv.last().cloned().unwrap_or_default(),
        };
        if argv
            .iter()
            .any(|arg| arg.starts_with("--proto:output_rule_attrs=owner,tags,target,tests,"))
        {
            return Ok(QueryResult {
                code: self
                    .standing_sources
                    .borrow()
                    .as_ref()
                    .map_or(Some(0), |sources| sources.code),
                stderr: Vec::new(),
                stdout: self.rules.borrow().clone(),
            });
        }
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
        if let Some(sources) = self.standing_sources.borrow().as_ref()
            && let Some(scopes) = source_scopes(argv, &expression)
        {
            let rules = self.rules.borrow();
            let records = String::from_utf8_lossy(&rules)
                .lines()
                .filter(|rule| in_scopes(rule, &scopes))
                .chain(String::from_utf8_lossy(&sources.stdout).lines())
                .collect::<Vec<_>>()
                .join("\n");
            return Ok(QueryResult {
                code: sources.code,
                stderr: Vec::new(),
                stdout: records.into_bytes(),
            });
        }
        if argv.iter().any(|arg| arg == "dump_repo_mapping")
            && (self.outputs.borrow().is_empty() || !self.repo_mapping.borrow().is_empty())
        {
            return Ok(QueryResult {
                code: Some(0),
                stderr: Vec::new(),
                stdout: serde_json::to_vec(&*self.repo_mapping.borrow())
                    .map_err(io::Error::other)?,
            });
        }
        if argv.iter().any(|arg| arg == "show_repo") {
            let definitions = self.repo_definitions.borrow();
            let shown: Option<Vec<&str>> = argv
                .iter()
                .filter(|arg| arg.starts_with("@@"))
                .map(|name| definitions.get(name).map(String::as_str))
                .collect();
            return Ok(QueryResult {
                code: Some(i32::from(shown.is_none())),
                stderr: Vec::new(),
                stdout: shown.unwrap_or_default().join("\n").into_bytes(),
            });
        }
        let mut outputs = self.outputs.borrow_mut();
        if outputs.is_empty() {
            if expression.starts_with("kind('rule', ") && !self.cannot_start.get() {
                return Ok(self.standing_rules.borrow().clone().unwrap_or(QueryResult {
                    code: Some(0),
                    stderr: Vec::new(),
                    stdout: Vec::new(),
                }));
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
            if let Some(scopes) = offline_graph_scopes(argv) {
                return Ok(QueryResult {
                    code: Some(0),
                    stderr: Vec::new(),
                    stdout: cli::graph_stdout(&standing_targets(
                        scopes,
                        &self.standing_inputs.borrow(),
                    ))
                    .into_bytes(),
                });
            }
            if argv.iter().any(|arg| arg == "graph") {
                return Ok(QueryResult {
                    code: Some(0),
                    stderr: Vec::new(),
                    stdout: br#"{"dependencies":[]}"#.to_vec(),
                });
            }
            return Err(io::Error::other("unscripted query"));
        }
        Ok(outputs.remove(0))
    }
}

fn source_scopes(argv: &[String], expression: &str) -> Option<Vec<String>> {
    if !argv.iter().any(|arg| arg == "--output=streamed_jsonproto")
        || argv
            .iter()
            .any(|arg| arg.starts_with("--proto:output_rule_attrs="))
    {
        return None;
    }
    let labels = expression
        .strip_prefix("kind('rule', ")
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or(expression)
        .strip_prefix("set(")?
        .strip_suffix(')')?;
    Some(
        labels
            .split_whitespace()
            .map(|label| label.trim_matches('"').to_owned())
            .collect(),
    )
}

fn in_scopes(rule: &str, scopes: &[String]) -> bool {
    let record: serde_json::Value = serde_json::from_str(rule).unwrap_or_default();
    record["rule"]["name"]
        .as_str()
        .is_some_and(|name| scopes.iter().any(|scope| pattern_covers(scope, name)))
}

fn offline_graph_scopes(argv: &[String]) -> Option<&str> {
    let has = |flag: &str| argv.iter().any(|arg| arg == flag);
    if !has("--repository_disable_download") || !has("--output=streamed_jsonproto") {
        return None;
    }
    argv.last()?.strip_prefix("deps(set(")?.strip_suffix("))")
}

fn standing_targets(scopes: &str, standing: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    scopes
        .split_whitespace()
        .map(|quoted| {
            let scope = quoted.trim_matches(['"', '\'']);
            let package = scope.strip_suffix("/...").unwrap_or(scope);
            let label = if package.contains(':') {
                package.to_owned()
            } else {
                let name = package.rsplit('/').next().unwrap_or(package);
                format!("{package}:{name}")
            };
            let inputs: Vec<&str> = standing
                .get(&label)
                .into_iter()
                .flatten()
                .map(String::as_str)
                .collect();
            graph_rule(&label, &inputs, &[])
        })
        .collect()
}

impl<C: Cli> Harness<C> {
    #[must_use]
    pub fn diagnostic(message: &str, fixable: bool) -> proto::Diagnostic {
        quality::diagnostic(message, fixable)
    }

    #[must_use]
    pub fn diagnostic_with(
        severity: i32,
        tool: &str,
        path: &str,
        message: &str,
        fixable: bool,
    ) -> proto::Diagnostic {
        quality::diagnostic_with(severity, tool, path, message, fixable)
    }

    pub fn env<'input>(
        &'input self,
        runner: &'input dyn Runner,
        out: &'input mut Vec<u8>,
        err: &'input mut Vec<u8>,
    ) -> Env<'input> {
        self.env_with(runner, out, err)
    }

    pub fn env_with<'input, O, E>(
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
            tree: &self.tree,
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

    fn execute(invocation: &Invocation, env: &mut Env<'_>) -> i32 {
        let tree = C::source_tree(invocation, env.workspace);
        C::execute(
            invocation,
            Env {
                tree: &tree,
                out: &mut *env.out,
                err: &mut *env.err,
                ..*env
            },
        )
    }

    pub fn execute_with<R>(&self, inv: &Invocation, runner: &R) -> (i32, String, String)
    where
        R: Runner,
    {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = Self::execute(inv, &mut self.env(runner, &mut out, &mut err));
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

    #[must_use]
    pub fn new(name: &str) -> Self {
        let workspace_guard = dx_test_scratch::tempdir(&format!("dx-exec-test-{name}-ws-"));
        let temp_guard = dx_test_scratch::tempdir(&format!("dx-exec-test-{name}-tmp-"));
        let workspace = workspace_guard.path().to_path_buf();
        let temp = temp_guard.path().to_path_buf();
        let cwd = workspace.clone();
        dx_atomic_fs::skip_flushes();
        dx_test_git::pin_git();
        dx_testing::empty_git_repo(&workspace);
        let output_base = temp.join("output-base");
        std::fs::create_dir_all(output_base.join("external")).expect("output base");
        Self {
            temp_guard,
            workspace_guard,
            actions: ActionTally::default(),
            app_code: None,
            app_signal: None,
            audit_today: Some(TEST_AUDIT_TODAY.to_owned()),
            bazel_code: 0i32,
            bep_tail: Vec::new(),
            build_argv: Rc::new(RefCell::new(Vec::new())),
            build_metrics: None,
            cli: PhantomData,
            cwd,
            edit_commit_json: None,
            fail_target: false,
            failed_labels: Vec::new(),
            free_disk_bytes: None,
            generate_code: None,
            intended: None,
            io_error: false,
            launch_codes: Vec::new(),
            lock_warnings: None,
            patch: None,
            pinned_tools: ["DX_CARGO_BIN", "DX_RUSTC_BIN"]
                .into_iter()
                .map(|var| {
                    (
                        var.to_owned(),
                        dx_process::PinnedVar::Path(std::env::temp_dir().join(var)),
                    )
                })
                .collect(),
            proc_root: PathBuf::from("/proc"),
            query: ScriptQuery {
                calls: RefCell::new(Vec::new()),
                cannot_start: Cell::new(false),
                checkout_git_outputs: RefCell::new(Vec::new()),
                expressions: RefCell::new(Vec::new()),
                free_disk_bytes: Cell::new(None),
                git_calls: RefCell::new(Vec::new()),
                git_outputs: RefCell::new(Vec::new()),
                images_outputs: RefCell::new(Vec::new()),
                info: RefCell::new(None),
                info_calls: RefCell::new(Vec::new()),
                output_base,
                outputs: RefCell::new(Vec::new()),
                rules: RefCell::new(checked_files(&["//src:a.py"])),
                standing_inputs: RefCell::new(BTreeMap::new()),
                standing_rules: RefCell::new(None),
                repo_definitions: RefCell::new(BTreeMap::new()),
                repo_mapping: RefCell::new(BTreeMap::new()),
                standing_sources: RefCell::new(None),
                targets: RefCell::default(),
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
            tool_version: None,
            temp,
            tree: SourceTree::changing(&workspace),
            unterminated_bep: false,
            workspace,
        }
    }

    pub fn parse_words(&self, words: &[&str], ci: bool) -> Result<Invocation, String> {
        let inv = args::parse_with_ci(&cli::strings(words), &|_| None, ci)
            .map_err(|error| format!("dx: {error}\n{}\n", help::usage_banner()))?;
        args::apply_here(&inv, &self.workspace, &self.cwd)
            .map_err(|detail| format!("dx: {detail}\n"))
    }

    pub fn paths_result(&self, paths: &[&str], changes: Vec<proto::FileEdits>) -> Vec<u8> {
        quality::paths_result(&self.workspace, paths, changes)
    }

    pub fn probe_streams<O, E>(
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
            vars: self.vars(),
        };
        let query = RepositoryOptionsQuery::new(&self.query, inv.raw_bazel_options());
        let mut env = self.env_with(&probe, out, err);
        env.query_runner = &query;
        let code = Self::execute(inv, &mut env);
        let argv = probe.seen.borrow().clone();
        ProbeRun {
            argv,
            code,
            err: String::new(),
            out: String::new(),
        }
    }

    pub fn probe_with(&self, inv: &Invocation, codes: &[Option<i32>]) -> ProbeRun {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut run = self.probe_streams(inv, codes, &mut out, &mut err);
        run.err = String::from_utf8(err).expect("stderr");
        run.out = String::from_utf8(out).expect("stdout");
        run
    }

    pub fn replacement(&self, replacement: &[u8]) -> proto::FileEdits {
        quality::replacement_in(&self.workspace, "src/a.py", replacement)
    }

    #[must_use]
    pub fn replacement_at(
        path: &str,
        original_digest: Vec<u8>,
        edits: Vec<proto::Edit>,
    ) -> proto::FileEdits {
        quality::replacement_at(path, original_digest, edits)
    }

    pub fn replacement_in(&self, path: &str, replacement: &[u8]) -> proto::FileEdits {
        quality::replacement_in(&self.workspace, path, replacement)
    }

    #[must_use]
    pub fn result_full(
        initial: Vec<proto::Diagnostic>,
        terminal: Vec<proto::Diagnostic>,
        replacements: Vec<proto::FileEdits>,
        snapshots: Vec<FileSnapshot>,
    ) -> Vec<u8> {
        quality::result_full(initial, terminal, replacements, snapshots)
    }

    pub fn run(&self, words: &[&str]) -> (i32, String, String) {
        self.run_with_ci(words, false)
    }

    pub fn run_streams<R, O, E>(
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
        Self::execute(inv, &mut self.env_with(runner, out, err))
    }

    pub fn run_with_ci(&self, words: &[&str], ci: bool) -> (i32, String, String) {
        let inv = match self.parse_words(words, ci) {
            Ok(inv) => inv,
            Err(detail) => return (2, String::new(), detail),
        };
        let runner = self.runner();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut env = self.env(&runner, &mut out, &mut err);
        env.ci = ci;
        let code = Self::execute(&inv, &mut env);
        (
            code,
            String::from_utf8(out).expect("stdout"),
            String::from_utf8(err).expect("stderr"),
        )
    }

    pub fn run_with_fs(
        &self,
        words: &[&str],
        fs: &dx_exec_quality::WriteAtomic,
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

    pub fn runner(&self) -> FakeRunner {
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
                lock_warnings: self.lock_warnings.clone(),
                patch: self.patch.clone(),
                pinned_tools: self.pinned_tools.clone(),
                recorded_lock: self.recorded_lock.clone(),
                seen_cwd: Rc::clone(&self.seen_cwd),
                seen_env: Rc::clone(&self.seen_env),
                skip_bep: self.skip_bep,
                tool_version: self.tool_version.clone(),
                vars: self.vars(),
            };
        }
        let staged = self.staged_artifacts();
        for entry in &staged {
            let (artifact, bytes) = (&entry.0, &entry.1);
            dx_testing::write(artifact, bytes);
        }
        let mut lines = Vec::new();
        if staged.is_empty() {
            lines.push(
                serde_json::json!({
                    "id": {"targetCompleted": {"label": "//test:corpus"}},
                    "completed": {"success": !self.fail_target, "outputGroup": result_groups(&[])},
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
                        "outputGroup": result_groups(&[&id]),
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
            lock_warnings: self.lock_warnings.clone(),
            patch: self.patch.clone(),
            pinned_tools: self.pinned_tools.clone(),
            recorded_lock: self.recorded_lock.clone(),
            seen_cwd: Rc::clone(&self.seen_cwd),
            seen_env: Rc::clone(&self.seen_env),
            skip_bep: self.skip_bep,
            tool_version: self.tool_version.clone(),
            vars: self.vars(),
        }
    }

    #[must_use]
    pub fn home(&self) -> PathBuf {
        self.temp.join("home")
    }

    #[must_use]
    pub fn vars(&self) -> Vec<(OsString, OsString)> {
        vec![("HOME".into(), self.home().into())]
    }

    pub fn staged_artifacts(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut staged = Vec::new();
        for (label, bytes) in &self.results {
            let safe = label.replace(['/', ':'], "_");
            staged.push((self.temp.join(format!("{safe}.pb")), bytes.clone()));
        }
        staged
    }

    #[must_use]
    pub fn composer_lock(name: &str) -> (Self, &'static dx_families::Hub) {
        let (harness, hub) = Self::hub_lock(name, "composer");
        harness.write_source(&format!("php/{}", hub.manifest), "{}");
        (harness, hub)
    }

    #[must_use]
    pub fn hub_lock(name: &str, ecosystem: &str) -> (Self, &'static dx_families::Hub) {
        let mut harness = Self::new(name);
        let hub = dx_families::hub(ecosystem).expect("setup.hubs entry");
        harness.write_source(
            "MODULE.bazel",
            &format!(
                "{e} = use_extension(\"{x}\", \"{e}\")\n{e}.{tag}(name = \"web\", lock = \"//php:{lock}\")\n",
                e = hub.extension_name(),
                x = hub.extension,
                tag = hub.tag.as_deref().expect("tag"),
                lock = hub.lock.as_deref().expect("lock"),
            ),
        );
        harness.write_source("BUILD.bazel", "");
        harness.write_source("php/BUILD.bazel", "");
        let manifest = format!("//php:{}", hub.manifest);
        harness.query.stand_checked(&[
            "//:BUILD.bazel",
            "//:MODULE.bazel",
            "//php:BUILD.bazel",
            &manifest,
        ]);
        harness.intended = Some(intended_witness("check", true, "", ""));
        harness.generate_code = Some(0i32);
        (harness, hub)
    }

    #[must_use]
    pub fn resolver_runs(&self, resolver: &str) -> Vec<Vec<String>> {
        self.build_argv
            .borrow()
            .iter()
            .filter(|argv| argv.iter().any(|arg| arg == resolver))
            .filter(|argv| argv.iter().any(|arg| arg == "--dir"))
            .cloned()
            .collect()
    }

    #[must_use]
    pub fn coverage(name: &str, tracefile: &[u8]) -> Self {
        let harness = Self::new(name);
        let uri = write_bep_artifact(&harness, "coverage.dat", tracefile);
        Self {
            raw_bep: Some(vec![test_result_line(
                "//a:t",
                &[(String::from("test.lcov"), uri)],
            )]),
            ..harness
        }
    }

    #[must_use]
    pub fn generate_witness(workspace_text: &str, name: &str) -> Self {
        let mut harness = Self::new(name);
        harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", workspace_text);
        harness.intended = Some(intended_witness(
            "default",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            "",
        ));
        harness
    }

    #[must_use]
    pub fn umbrella_clean(name: &str) -> Self {
        let mut harness = Self::new(name);
        harness.query.stand_sources(0, &["//src:a.py"]);
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![], vec![]),
        ));
        harness.intended = Some(intended_witness("check", true, "", ""));
        harness
    }

    #[must_use]
    pub fn umbrella_findings(name: &str) -> Self {
        let mut harness = Self::new(name);
        harness.query.stand_sources(0, &["//src:a.py"]);
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(
                vec![Self::diagnostic("unused", true)],
                vec![harness.replacement(b"y")],
            ),
        ));
        harness
    }

    #[must_use]
    pub fn two_file_replacements(name: &str) -> Self {
        let mut harness = Self::new(name);
        harness.write_source("src/a.py", "x = 1\n");
        harness.write_source("src/b.py", "a = 1\n");
        harness.query.stand_checked(&["//src:a.py", "//src:b.py"]);
        let changes = vec![
            harness.replacement_in("src/a.py", b"y"),
            harness.replacement_in("src/b.py", b"b"),
        ];
        let result = harness.paths_result(&["src/a.py", "src/b.py"], changes);
        drop(harness.results.insert("//test:corpus".to_owned(), result));
        harness
    }

    #[must_use]
    pub fn unused_build_dep(name: &str) -> Self {
        let mut harness = Self::new(name);
        harness.write_source(
            "p/BUILD.bazel",
            "rust_library(\n    name = \"unused_dep\",\n    deps = [\n        \":clean\",\n        \":used\",\n    ],\n)\n",
        );
        let mut diagnostic = Self::diagnostic("unused_crate_dependencies", false);
        diagnostic.path = String::new();
        diagnostic.start_byte = None;
        diagnostic.end_byte = None;
        diagnostic.build_dep = Some(proto::BuildDep {
            package: "p".to_owned(),
            target: "unused_dep".to_owned(),
            label: "@@//p:clean".to_owned(),
            ..Default::default()
        });
        let result = Self::result_full(vec![diagnostic.clone()], vec![diagnostic], vec![], vec![]);
        drop(harness.results.insert("//test:corpus".to_owned(), result));
        harness
    }

    pub fn valid_result(
        &self,
        initial: Vec<proto::Diagnostic>,
        replacements: Vec<proto::FileEdits>,
    ) -> Vec<u8> {
        quality::valid_result(&self.workspace, initial, replacements)
    }

    #[must_use]
    pub fn lock_inputs(&self, folder: &Path, ecosystem: &str) -> BTreeMap<String, String> {
        let hub = dx_families::hub(ecosystem).expect("registered hub");
        dx_lock::Spec::from(hub)
            .digests(&hub.sources, &self.workspace.join(folder))
            .expect("lock inputs")
    }

    pub fn write_dx_lock(&self, lock: &str, ecosystem: &str, packages: &serde_json::Value) {
        let folder = Path::new(lock).parent().expect("lock folder");
        let mut inputs = self.lock_inputs(folder, ecosystem);
        let toolchain = &dx_families::hub(ecosystem)
            .expect("registered hub")
            .toolchain_inputs;
        for label in toolchain {
            let (_, name) = label.rsplit_once(':').expect("toolchain label");
            drop(inputs.insert(name.to_owned(), "0".repeat(64)));
        }
        let text = serde_json::json!({
            "schema": 1,
            "ecosystem": ecosystem,
            "inputs": inputs,
            "packages": packages,
        });
        self.write_source(lock, &text.to_string());
    }

    pub fn write_source(&self, path: &str, text: &str) {
        quality::write_source(&self.workspace, path, text);
    }
}

#[derive(Debug)]
pub struct ProbeRun {
    pub argv: Vec<Vec<String>>,
    pub code: i32,
    pub err: String,
    pub out: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Launch {
    pub verb: String,
    pub targets: Vec<String>,
    pub app_args: Vec<String>,
}

impl Launch {
    #[must_use]
    pub fn new(verb: &str, targets: &[&str], app_args: &[&str]) -> Self {
        Self {
            verb: verb.to_owned(),
            targets: cli::strings(targets),
            app_args: cli::strings(app_args),
        }
    }

    fn of(argv: &[String]) -> Self {
        let split = argv
            .iter()
            .position(|arg| arg == "--")
            .unwrap_or(argv.len());
        let (bazel, app) = argv.split_at(split);
        let mut words = bazel
            .iter()
            .skip(1)
            .filter(|word| !word.starts_with('-'))
            .cloned();
        Self {
            verb: words.next().unwrap_or_default(),
            targets: words.collect(),
            app_args: app.iter().skip(1).cloned().collect(),
        }
    }
}

impl ProbeRun {
    #[must_use]
    pub fn launches(&self) -> Vec<Launch> {
        self.argv.iter().map(|argv| Launch::of(argv)).collect()
    }
}

struct ArgvProbe {
    codes: Vec<Option<i32>>,
    free_disk_bytes: Option<u64>,
    seen: Rc<RefCell<Vec<Vec<String>>>>,
    seen_env: SeenEnv,
    vars: Vec<(OsString, OsString)>,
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

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.vars.clone()
    }
}

#[derive(Debug)]
pub struct FakeRunner {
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
    pub lock_warnings: Option<String>,
    pub patch: Option<Vec<u8>>,
    pub pinned_tools: BTreeMap<String, dx_process::PinnedVar>,
    pub recorded_lock: Option<Vec<u8>>,
    pub seen_cwd: Rc<RefCell<Vec<PathBuf>>>,
    pub seen_env: SeenEnv,
    pub skip_bep: bool,
    pub tool_version: Option<String>,
    pub vars: Vec<(OsString, OsString)>,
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

    fn tool_version(&self, _path: &Path) -> Option<String> {
        self.tool_version.clone()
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
        if let (Some(warnings), Some(path)) = (
            self.lock_warnings.as_ref(),
            env.iter()
                .find_map(|&(key, value)| (key == dx_lock::WARNINGS_ENV).then_some(value)),
        ) {
            dx_atomic_fs::write_scratch(Path::new(path), warnings.as_bytes())?;
        }
        if !self.skip_bep
            && let Some(bep) = argv
                .iter()
                .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            dx_atomic_fs::write_scratch(Path::new(bep), &self.bep)?;
        }
        if let (Some(payload), Some(path)) = (
            self.patch.as_ref(),
            argv.iter().find_map(|arg| arg.strip_prefix("-patch=")),
        ) {
            dx_atomic_fs::write_scratch(Path::new(path), payload.as_ref())?;
        }
        if let Some(path) = env
            .iter()
            .find_map(|&(key, value)| (key == GENERATE_ENV_INTENDED).then_some(value))
        {
            if let Some(witness) = self.intended.as_ref() {
                let seen = self.seen_env.borrow();
                let applied_before = seen.split_last().is_some_and(|(_, earlier)| {
                    earlier.iter().any(|vars| applies_generation(vars))
                });
                let written = if applied_before {
                    settled_witness(witness)
                } else {
                    witness.clone()
                };
                dx_atomic_fs::write_scratch(Path::new(path), &written)?;
            }
            if let Some(code) = self.generate_code {
                return Ok(ChildStatus::exited(code));
            }
        }
        if let Some(lock) = self.recorded_lock.as_ref()
            && matches!(bazel_subcommand(argv), Some("mod" | "run" | "build"))
        {
            let path = cwd.join("MODULE.bazel.lock");
            if argv.iter().any(|arg| arg == "--lockfile_mode=error") {
                let current = std::fs::read(&path)? == *lock;
                return Ok(ChildStatus::exited(if current { 0 } else { 48 }));
            }
            if path.exists() {
                dx_atomic_fs::write_scratch(&path, lock)?;
            }
            if bazel_subcommand(argv) == Some("mod") {
                return Ok(ChildStatus::exited(0));
            }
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

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.vars.clone()
    }
}

#[derive(Debug)]
pub struct ManagedStageFixture {
    pub artifacts_guard: dx_test_scratch::TempDir,
    pub first: PathBuf,
    pub second: PathBuf,
    pub workspace_guard: dx_test_scratch::TempDir,
}

impl ManagedStageFixture {
    #[must_use]
    pub fn workspace(&self) -> &Path {
        self.workspace_guard.path()
    }
}

#[derive(Debug)]
pub struct CheckRunner<R> {
    pub builds: RefCell<Vec<Vec<String>>>,
    pub events: Vec<String>,
    pub inner: R,
}

impl<R: Runner> Runner for CheckRunner<R> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        if !builds_checks(argv) {
            return self.inner.run(argv, cwd, env);
        }
        self.builds.borrow_mut().push(argv.to_vec());
        let scope = build_labels(argv);
        let built = |line: &str| {
            let event: serde_json::Value = serde_json::from_str(line).expect("event line");
            let label = ["targetCompleted", "actionCompleted"]
                .iter()
                .find_map(|kind| event["id"][kind]["label"].as_str());
            scope.is_empty()
                || label.is_none_or(|wanted| {
                    scope.iter().any(|arg| {
                        dx_bep::target_key(arg).map_or_else(
                            || check_kind(wanted).is_none(),
                            |key| Some(key) == dx_bep::target_key(wanted),
                        )
                    })
                })
        };
        let mut lines = Vec::new();
        let mut failed = false;
        for line in &self.events {
            if built(line) {
                failed |= line.contains(r#""success":false"#);
                lines.push(line.clone());
            }
        }
        lines.push(LAST_EVENT.to_owned());
        if let Some(bep) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            dx_atomic_fs::write_scratch(Path::new(bep), &encode_bep(&lines.join("\n"))?)?;
        }
        Ok(ChildStatus::exited(i32::from(failed)))
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

pub fn encode_bep(lines: &str) -> io::Result<Vec<u8>> {
    dx_bep_testing::encode_stream(lines).map_err(io::Error::other)
}

pub fn install_fake_bazel(bin: &Path) {
    drop(dx_testing::stub_tool(bin, "bazel"));
}

#[must_use]
pub fn cut_off_bep(event: &str) -> Vec<u8> {
    let mut frame = encode_bep(event).expect("event");
    let _cut = frame.pop();
    frame
}

pub const PYPROJECT: &str = r#"
[project]
name = "project"
version = "0.1.0"
requires-python = ">=3.9"
dependencies = ["anyio>=4"]
"#;
pub const UV_LOCK: &str = r#"
version = 1
requires-python = ">=3.9"

[[package]]
name = "anyio"
version = "4.0.0"
source = { registry = "https://pypi.org/simple" }
"#;
pub const ACME_MODULE: &str = "module(name = \"acme_renamed\", version = \"1.2.3\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";
pub const SAMPLE_MODULE: &str = "module(name = \"sample\", version = \"0.0.0\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";

pub fn expect_args_contain<S>(argv: &[S], wanted: &[&str])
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

#[must_use]
pub fn intended_witness(mode: &str, complete: bool, files: &str, ignored: &str) -> Vec<u8> {
    let result = if files.trim().is_empty() {
        "clean"
    } else {
        "diff_found"
    };
    intended_witness_with_result(mode, result, complete, files, ignored)
}

#[must_use]
pub fn applies_generation(vars: &[(String, String)]) -> bool {
    vars.iter()
        .any(|pair| pair.0 == GENERATE_ENV_MODE && pair.1 == "default")
}

#[must_use]
pub fn settled_witness(witness: &[u8]) -> Vec<u8> {
    let Ok(mut manifest) = serde_json::from_slice::<serde_json::Value>(witness) else {
        return witness.to_vec();
    };
    if manifest["mode"] == "default"
        && manifest["files"]
            .as_array()
            .is_some_and(|files| !files.is_empty())
    {
        manifest["files"] = serde_json::json!([]);
        if manifest["result"] == "diff_found" {
            manifest["result"] = serde_json::json!("clean");
        }
    }
    serde_json::to_vec(&manifest).expect("witness JSON")
}

#[must_use]
pub fn intended_witness_failed(mode: &str, errors: &str) -> Vec<u8> {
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

#[must_use]
pub fn intended_witness_with_result(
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

#[must_use]
pub fn intended_modify(path: &str, original: &[u8], candidate: &[u8]) -> String {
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

#[must_use]
pub fn intended_create(path: &str, content: &[u8]) -> String {
    serde_json::json!({
        "path": path,
        "scope_index": 0i32,
        "create_content": STANDARD.encode(content),
    })
    .to_string()
}

#[must_use]
pub fn intended_ignored(path: &str, language: &str, import: &str) -> String {
    serde_json::json!({
        "path": path,
        "language": language,
        "import": import,
        "scope_index": 0i32,
    })
    .to_string()
}

pub fn write_bep_artifact<C: Cli>(harness: &Harness<C>, name: &str, bytes: &[u8]) -> String {
    let path = harness.temp.join(name);
    dx_testing::write(&path, bytes);
    format!("file://{}", path.display())
}

const SOURCES_ASPECT: &str = "//core/quality:coverage_sources.bzl%dx_coverage_sources_aspect";

#[must_use]
pub fn sources_completed(label: &str, success: bool, set: &str) -> String {
    let mut completed = serde_json::json!({"success": success});
    if success {
        completed["outputGroup"] =
            serde_json::json!([{"name": "dx_coverage_sources", "fileSets": [{"id": set}]}]);
    }
    serde_json::json!({
        "id": {"targetCompleted": {"label": label, "aspect": SOURCES_ASPECT}},
        "completed": completed,
    })
    .to_string()
}

#[must_use]
pub fn sources_set(set: &str, uri: &str) -> String {
    serde_json::json!({
        "id": {"namedSet": {"id": set}},
        "namedSetOfFiles": {"files": [{"name": "lib.dx_coverage_sources.txt", "uri": uri}]},
    })
    .to_string()
}

pub fn write_manifest_sources<C: Cli>(harness: &Harness<C>, manifest: &str) {
    for path in manifest.lines().filter_map(|line| {
        line.strip_prefix("prod source ")
            .or_else(|| line.strip_prefix("test source "))
    }) {
        let file = harness.workspace.join(path);
        if file.exists() {
            continue;
        }
        dx_testing::write(&file, "x\n".repeat(5));
    }
}

#[must_use]
pub fn without_bep_file(argv: &[String]) -> Vec<String> {
    argv.iter()
        .filter(|arg| !arg.starts_with("--build_event_binary_file="))
        .cloned()
        .collect()
}

#[must_use]
pub fn bazel_argv(verb: &str, options: &[&str], tail: &[&str]) -> Vec<String> {
    [
        &[
            "bazel",
            "--nohome_rc",
            "--nosystem_rc",
            verb,
            "--config=dx_build_dev",
        ],
        options,
        &[
            "--track_incremental_state",
            "--keep_state_after_build",
            "--nodiscard_analysis_cache",
            "--@rules_dx//config:clippy_output_diagnostics=true",
            "--@rules_dx//config:rustc_output_diagnostics=true",
        ],
        tail,
    ]
    .concat()
    .into_iter()
    .map(str::to_owned)
    .collect()
}

#[must_use]
pub fn build_metrics_line(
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

#[must_use]
pub fn finished_actions(out: &str) -> Option<serde_json::Value> {
    let finished = out
        .lines()
        .rev()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("event line"))
        .find(|event| event["event"] == "command_finished")?;
    finished.get("actions").cloned()
}

#[must_use]
pub fn test_result_line(label: &str, entries: &[(String, String)]) -> String {
    test_result_identity_line(label, 1, 1, 1, entries)
}

#[must_use]
pub fn test_result_identity_line(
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

#[must_use]
pub fn test_attempt_line(attempt: u32, status: &str, cached: Option<bool>, uri: String) -> String {
    test_result_full_line(&TestResultArgs {
        attempt,
        cached,
        configuration: None,
        duration_millis: None,
        entries: &[(String::from("test.xml"), uri)],
        label: "//a:t",
        run: 1,
        shard: 1,
        status,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct TestResultArgs<'a> {
    pub attempt: u32,
    pub cached: Option<bool>,
    pub configuration: Option<&'a str>,
    pub duration_millis: Option<u64>,
    pub entries: &'a [(String, String)],
    pub label: &'a str,
    pub run: u32,
    pub shard: u32,
    pub status: &'a str,
}

#[must_use]
pub fn test_result_full_line(args: &TestResultArgs<'_>) -> String {
    let TestResultArgs {
        attempt,
        cached,
        configuration,
        duration_millis,
        entries,
        label,
        run,
        shard,
        status,
    } = *args;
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

#[must_use]
pub fn test_summary_line(label: &str, shard_count: u32) -> String {
    serde_json::json!({
        "id": {"testSummary": {"label": label}},
        "testSummary": {"overallStatus": "PASSED", "shardCount": shard_count},
    })
    .to_string()
}

#[must_use]
pub fn test_flaky_summary_line(label: &str) -> String {
    serde_json::json!({
        "id": {"testSummary": {"label": label}},
        "testSummary": {"overallStatus": "FLAKY", "attemptCount": 2i32},
    })
    .to_string()
}

pub fn coverage_minimums<C: Cli>(harness: &Harness<C>, setting: &str) {
    harness.write_source(
        "MODULE.bazel",
        &dx_test_scratch::dx_module(&format!("dx.settings({setting})")),
    );
}

pub fn commit_clean_pair<C: Cli>(harness: &Harness<C>, env: char, gen_id: char) -> String {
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

#[must_use]
pub fn managed_shard_bep(shard: &Path, group: &str) -> Vec<String> {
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

#[must_use]
pub fn managed_stage_fixture(name: &str) -> ManagedStageFixture {
    let workspace_guard = dx_test_scratch::tempdir(&format!("dx-exec-test-{name}-ws-"));
    let artifacts_guard = dx_test_scratch::tempdir(&format!("dx-exec-test-{name}-artifacts-"));
    let first = artifacts_guard.path().join("first.txt");
    let second = artifacts_guard.path().join("second.txt");
    dx_testing::write(&first, "first");
    dx_testing::write(&second, "second");
    ManagedStageFixture {
        artifacts_guard,
        first,
        second,
        workspace_guard,
    }
}

#[track_caller]
pub fn assert_leaf(leaf: &Path, artifact: &Path) {
    if cfg!(unix) {
        assert_eq!(std::fs::read_link(leaf).expect("leaf"), artifact);
    }
    assert_eq!(
        std::fs::read(leaf).expect("leaf bytes"),
        std::fs::read(artifact).expect("artifact bytes")
    );
}

#[must_use]
pub fn codegen_entry(logical: &str, artifact: &Path) -> dx_codegen::ProjectionEntry {
    dx_codegen::ProjectionEntry {
        artifact: artifact.to_string_lossy().into_owned(),
        import_root: String::new(),
        logical_path: logical.to_owned(),
        namespace: String::new(),
        replaces: String::new(),
    }
}

#[must_use]
pub fn codegen_replacement_entry(logical: &str, artifact: &Path) -> dx_codegen::ProjectionEntry {
    dx_codegen::ProjectionEntry {
        artifact: artifact.to_string_lossy().into_owned(),
        import_root: String::new(),
        logical_path: logical.to_owned(),
        namespace: String::new(),
        replaces: logical.to_owned(),
    }
}

#[must_use]
pub fn env_entry(key: &str, value: &str, artifact: &Path) -> dx_env_plan::ProjectionEntry {
    dx_env_plan::ProjectionEntry {
        artifact: artifact.to_string_lossy().into_owned(),
        key: key.to_owned(),
        value: value.to_owned(),
    }
}

#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) {
    let mut permissions = std::fs::metadata(path)
        .expect("mode metadata")
        .permissions();
    PermissionsExt::set_mode(&mut permissions, mode);
    std::fs::set_permissions(path, permissions).expect("set mode");
}

pub fn stderr_file<C: Cli>(harness: &Harness<C>, name: &str, text: &str) -> String {
    let dir = harness.temp.join("stderr");
    let path = dir.join(name);
    dx_testing::write(&path, text);
    format!("file://{}", path.to_string_lossy())
}

#[must_use]
pub fn failed_action(label: &str, config: &str, mnemonic: &str, output: &str, uri: &str) -> String {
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
#[must_use]
pub fn reader_gone(writer: &io::PipeWriter, wait: Duration) -> bool {
    fd::wait_readable(writer, wait).expect("poll")
}

#[cfg(unix)]
pub fn hang_up(reader: io::PipeReader, writer: &io::PipeWriter) {
    drop(reader);
    while !reader_gone(writer, Duration::from_secs(1)) {}
}

#[cfg(unix)]
#[must_use]
pub fn closed_pipe() -> io::PipeWriter {
    let (reader, writer) = io::pipe().expect("pipe");
    hang_up(reader, &writer);
    writer
}

#[cfg(windows)]
#[must_use]
pub fn closed_pipe() -> io::PipeWriter {
    let (reader, writer) = io::pipe().expect("pipe");
    drop(reader);
    writer
}

pub fn quiet_proc<C: Cli>(harness: &Harness<C>) -> PathBuf {
    let proc_root = harness.workspace.join("quiet-proc");
    std::fs::create_dir_all(&proc_root).expect("empty process table");
    proc_root
}

#[must_use]
pub fn build_labels(argv: &[String]) -> Vec<String> {
    argv.iter()
        .filter(|arg| !arg.starts_with('-') && arg.contains("//"))
        .cloned()
        .collect()
}

#[must_use]
pub fn result_groups(sets: &[&str]) -> Vec<serde_json::Value> {
    let file_sets: Vec<serde_json::Value> = sets
        .iter()
        .map(|id| serde_json::json!({"id": id}))
        .collect();
    ["dx_results", "dx_results_unsafe"]
        .map(|name| serde_json::json!({"name": name, "fileSets": file_sets}))
        .to_vec()
}

#[must_use]
pub fn mixed_findings<C: Cli>(name: &str, lint_succeeds: bool) -> (Harness<C>, Vec<String>) {
    let harness = Harness::umbrella_clean(name);
    let events = [
        check_events(&harness, "format", "format finding", true),
        check_events(&harness, "lint", "lint finding", lint_succeeds),
        check_events(&harness, "typecheck", "", true),
    ]
    .concat();
    (harness, events)
}

pub fn clean_check_events<C: Cli>(harness: &Harness<C>) -> Vec<String> {
    CHECK_KINDS
        .into_iter()
        .flat_map(|kind| check_events(harness, kind, "", true))
        .collect()
}

#[must_use]
pub fn builds_checks(argv: &[String]) -> bool {
    argv.iter()
        .filter_map(|arg| arg.strip_prefix("--output_groups="))
        .any(|groups| {
            groups
                .split(',')
                .any(|group| group == plan::SKIP_OUTPUT_GROUP)
        })
}

#[must_use]
pub fn check_kind(label: &str) -> Option<&'static str> {
    let (_, suffix) = label.rsplit_once('.')?;
    CHECK_KINDS.into_iter().find(|kind| *kind == suffix)
}

pub fn umbrella_invocation<C: Cli>(harness: &Harness<C>, words: &[&str]) -> Invocation {
    let parsed = args::parse_with_ci(&cli::strings(words), &|_| None, false).expect("parse");
    args::apply_here(&parsed, &harness.workspace, &harness.cwd).expect("workspace")
}

pub fn check_events<C: Cli>(
    harness: &Harness<C>,
    kind: &str,
    finding: &str,
    success: bool,
) -> Vec<String> {
    let label = format!("{CORPUS}.{kind}");
    let result = if finding.is_empty() {
        harness.valid_result(vec![], vec![])
    } else {
        harness.valid_result(vec![quality::diagnostic(finding, false)], vec![])
    };
    let result_uri = write_bep_artifact(harness, &format!("{kind}.pb"), &result);
    let note = format!("{kind}-tool: skipped, not pinned for this platform\n");
    let skip_uri = write_bep_artifact(harness, &format!("{kind}.skip"), note.as_bytes());
    let set = |id: String, uri: &str| {
        serde_json::json!({"id": {"namedSet": {"id": id}}, "namedSetOfFiles": {"files": [{"uri": uri}]}})
            .to_string()
    };
    let mut groups = result_groups(&[&format!("{kind}-r")]);
    groups.push(serde_json::json!({
        "name": plan::SKIP_OUTPUT_GROUP, "fileSets": [{"id": format!("{kind}-s")}],
    }));
    let completed = serde_json::json!({
        "id": {"targetCompleted": {"label": label}},
        "completed": {"success": success, "outputGroup": groups},
    })
    .to_string();
    let mut events = vec![
        set(format!("{kind}-r"), &result_uri),
        set(format!("{kind}-s"), &skip_uri),
        completed,
    ];
    if !success {
        let stderr = stderr_file(harness, kind, "error: the tool failed\n");
        events.push(failed_action(
            &label,
            "c1",
            "Lint",
            "out/corpus.lint",
            &stderr,
        ));
    }
    events
}

fn check_rule(name: &str, tags: &[&str], srcs: &[&str], attributes: &[(&str, &str)]) -> String {
    let mut attribute = vec![
        serde_json::json!({"name": "tags", "type": "STRING_LIST", "stringListValue": tags}),
        serde_json::json!({"name": "srcs", "type": "LABEL_LIST", "stringListValue": srcs}),
    ];
    attribute.extend(attributes.iter().map(
        |entry| serde_json::json!({"name": entry.0, "type": "STRING", "stringValue": entry.1}),
    ));
    serde_json::json!({
        "type": "RULE",
        "rule": {"name": name, "ruleClass": "rust_library", "attribute": attribute},
    })
    .to_string()
}

fn owner_rules(owner: &str, srcs: &[&str], kinds: &[&str], manual: bool) -> Vec<String> {
    let mut owner_tags = vec!["dx-has-checks"];
    if manual {
        owner_tags.push("manual");
    }
    let mut rules = vec![check_rule(owner, &owner_tags, srcs, &[])];
    let name = owner.rsplit(':').next().unwrap_or(owner);
    for kind in kinds {
        let tag = format!("dx-{kind}");
        let mut tags = vec!["dx-check", &tag];
        if manual {
            tags.push("dx-manual-owner");
        }
        rules.push(check_rule(
            &format!("{owner}.{kind}"),
            &tags,
            &[],
            &[("owner", name), ("target", owner)],
        ));
    }
    rules
}

#[must_use]
pub fn check_target_rules(kinds: &[&str]) -> Vec<u8> {
    let mut rules = owner_rules("//p:x", &[], kinds, false);
    rules.extend(owner_rules("//p:hand", &[], kinds, true));
    let mut quiet = vec!["dx-has-checks".to_owned()];
    quiet.extend(kinds.iter().map(|kind| format!("no-{kind}")));
    let quiet: Vec<&str> = quiet.iter().map(String::as_str).collect();
    rules.push(check_rule("//p:quiet", &quiet, &[], &[]));
    rules.join("\n").into_bytes()
}

pub fn check_target_events<C: Cli>(
    harness: &Harness<C>,
    label: &str,
    diagnostics: Vec<proto::Diagnostic>,
) -> Vec<String> {
    let set = label.replace(['/', ':'], "_");
    let uri = write_bep_artifact(
        harness,
        &format!("{set}.pb"),
        &harness.valid_result(diagnostics, vec![]),
    );
    [
        serde_json::json!({
            "id": {"namedSet": {"id": set}},
            "namedSetOfFiles": {"files": [{"uri": uri}]},
        }),
        serde_json::json!({
            "id": {"targetCompleted": {"label": label}},
            "completed": {"success": true, "outputGroup": result_groups(&[&set])},
        }),
    ]
    .map(|event| event.to_string())
    .into()
}

#[must_use]
pub fn failed_target(label: &str) -> String {
    serde_json::json!({
        "id": {"targetCompleted": {"label": label}},
        "completed": {"success": false},
    })
    .to_string()
}
