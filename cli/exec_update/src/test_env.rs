use core::cell::RefCell;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::Ecosystem;
use dx_exec_core::common::{ActionTally, Env};
use dx_plan::args::{Command, Invocation};
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::{ChildStatus, Runner};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;

pub(crate) struct NoQuery;

impl QueryRunner for NoQuery {
    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Ok(QueryResult {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

pub(crate) struct ExitZero;

impl Runner for ExitZero {
    fn run(&self, _argv: &[String], _cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        Ok(ChildStatus::exited(0))
    }
}

pub(crate) enum Content {
    Bytes(&'static [u8]),
    Directory,
}

pub(crate) const UNUSABLE_MANIFESTS: [(&str, Content, i32); 3] = [
    ("directory", Content::Directory, dx_error::EXIT_INFRA),
    (
        "not TOML",
        Content::Bytes(b"[package\n"),
        dx_error::EXIT_FAILURE,
    ),
    (
        "not UTF-8",
        Content::Bytes(b"[package]\nname = \"\xff\"\n"),
        dx_error::EXIT_FAILURE,
    ),
];

pub(crate) struct TestEnv {
    _temp_guard: dx_test_scratch::TempDir,
    _workspace_guard: dx_test_scratch::TempDir,
    actions: ActionTally,
    proc_root: PathBuf,
    query: NoQuery,
    pub(crate) temp: PathBuf,
    tree: SourceTree,
    pub(crate) workspace: PathBuf,
}

impl TestEnv {
    pub(crate) fn cargo_set(&self, manifest: &Content, lock: &str) {
        let (toml, lockfile) = (
            Ecosystem::Cargo.manifest_name(),
            Ecosystem::Cargo.lockfile(),
        );
        dx_test_scratch::write_file(
            &self.workspace,
            "MODULE.bazel",
            &format!(
                "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"dx_crates\", cargo_lock = \"//rs:{lockfile}\", cargo_toml = \"//rs:{toml}\")\nuse_repo(crate, \"dx_crates\")\n"
            ),
        );
        dx_test_scratch::write_file(&self.workspace, &format!("rs/{lockfile}"), lock);
        let path = self.workspace.join("rs").join(toml);
        match *manifest {
            Content::Bytes(bytes) => fs::write(path, bytes),
            Content::Directory => fs::create_dir_all(path),
        }
        .expect("manifest");
    }

    pub(crate) fn env<'input>(
        &'input self,
        runner: &'input dyn Runner,
        out: &'input mut Vec<u8>,
        err: &'input mut Vec<u8>,
    ) -> Env<'input> {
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
            audit_today: Some("2026-01-15"),
            actions: &self.actions,
            proc_root: &self.proc_root,
            edit_commit_json: None,
        }
    }

    pub(crate) fn new(name: &str) -> Self {
        let workspace_guard = dx_test_scratch::tempdir(&format!("dx-exec-update-test-{name}-ws-"));
        let temp_guard = dx_test_scratch::tempdir(&format!("dx-exec-update-test-{name}-tmp-"));
        let workspace = workspace_guard.path().to_path_buf();
        let git = workspace.join(".git");
        for dir in ["objects", "refs"] {
            fs::create_dir_all(git.join(dir)).expect("git dir");
        }
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").expect("git HEAD");
        Self {
            tree: SourceTree::changing(&workspace),
            workspace,
            temp: temp_guard.path().to_path_buf(),
            _workspace_guard: workspace_guard,
            _temp_guard: temp_guard,
            query: NoQuery,
            actions: ActionTally::default(),
            proc_root: PathBuf::from("/proc"),
        }
    }

    pub(crate) fn runner() -> ExitZero {
        ExitZero
    }
}

pub(crate) struct Released {
    pub code: i32,
    pub json: &'static str,
    pub seen: RefCell<Vec<Vec<String>>>,
}

impl Released {
    pub(crate) fn new(json: &'static str, code: i32) -> Self {
        Self {
            json,
            code,
            seen: RefCell::new(Vec::new()),
        }
    }
}

impl Runner for Released {
    fn run(&self, argv: &[String], _cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.seen.borrow_mut().push(argv.to_vec());
        if let Some(at) = argv.iter().position(|arg| arg == "--released") {
            fs::write(&argv[at + 1], self.json)?;
        }
        Ok(ChildStatus::exited(self.code))
    }
}

pub(crate) fn dispatch(invocation: &Invocation, env: Env<'_>) -> i32 {
    if invocation.command == Command::Update {
        crate::execute_update(invocation, env, &dispatch)
    } else {
        1
    }
}
