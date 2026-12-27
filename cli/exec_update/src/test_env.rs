use core::cell::RefCell;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::{self, Ecosystem, ResolvedSet, ResolvedTarget, Selection};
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
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        let is_module_graph = argv.iter().any(|arg| arg == "graph");
        Ok(QueryResult {
            code: Some(0),
            stdout: if is_module_graph {
                br#"{"dependencies":[]}"#.to_vec()
            } else {
                Vec::new()
            },
            stderr: Vec::new(),
        })
    }
}

pub(crate) struct NoBazel;

impl QueryRunner for NoBazel {
    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Err(io::Error::other("no bazel"))
    }
}

pub(crate) struct GraphRules<'input> {
    pub rules: &'input [(&'input str, &'input [&'input str])],
}

impl QueryRunner for GraphRules<'_> {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        let has = |word: &str| argv.iter().any(|arg| arg == word);
        let stdout = if has("dump_repo_mapping") {
            r#"{"dx_crates": "rules_rs++crate+dx_crates", "dx_workspace": "rules_dx++dx+dx_workspace"}"#.to_owned()
        } else {
            assert!(has("--output=streamed_jsonproto"), "{argv:?}");
            self.rules
                .iter()
                .map(|&(name, inputs)| {
                    let rule = serde_json::json!({"name": name, "ruleInput": inputs});
                    serde_json::json!({"type": "RULE", "rule": rule}).to_string()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        Ok(QueryResult {
            code: Some(0),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    }
}

pub(crate) const CARGO_AND_NPM: &str = r#"crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(name = "crates", cargo_lock = "//rs:Cargo.lock", cargo_toml = "//rs:Cargo.toml")
use_repo(crate, "crates")
npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
npm.npm_translate_lock(name = "npm", pnpm_lock = "//web:pnpm-lock.yaml")
use_repo(npm, "npm")
"#;

pub(crate) fn all_sets(root: &Path) -> Vec<ResolvedTarget> {
    dependency_sets::load(root)
        .expect("sets")
        .map(|found| found.sets)
        .unwrap_or_default()
        .iter()
        .map(|set| ResolvedTarget {
            set: ResolvedSet::of(set),
            request: Selection::Full,
        })
        .collect()
}

pub(crate) struct ExitZero;

impl Runner for ExitZero {
    fn run(&self, _argv: &[String], _cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        Ok(ChildStatus::exited(0))
    }
}

pub(crate) const LAUNCH_ERRORS: [(io::ErrorKind, i32); 2] = [
    (io::ErrorKind::NotFound, dx_error::EXIT_FAILURE),
    (io::ErrorKind::PermissionDenied, dx_error::EXIT_INFRA),
];

pub(crate) struct CannotStart(pub io::ErrorKind);

impl Runner for CannotStart {
    fn run(&self, _argv: &[String], _cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        Err(io::Error::from(self.0))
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

pub(crate) struct Hub {
    pub ecosystem: Ecosystem,
    pub locks: &'static [(&'static str, &'static str)],
    pub module: [&'static str; 2],
}

pub(crate) const UV: Hub = Hub {
    ecosystem: Ecosystem::Uv,
    locks: &[("uv.lock", "version = 1\n")],
    module: [
        r#"uv = use_extension("@rules_py//uv:extensions.bzl", "uv")"#,
        r#"uv.project(hub_name = "deps", lock = "//app:uv.lock", pyproject = "//app:pyproject.toml")"#,
    ],
};

pub(crate) const HUBS: &[Hub] = &[
    Hub {
        ecosystem: Ecosystem::Composer,
        locks: &[
            ("composer.lock.json", "{\"packages\": []}"),
            ("composer.lock", "{\"packages\": []}"),
        ],
        module: [
            r#"composer = use_extension("@rules_dx//php:extensions.bzl", "composer")"#,
            r#"composer.lock(name = "deps", lock = "//app:composer.lock.json")"#,
        ],
    },
    Hub {
        ecosystem: Ecosystem::Dub,
        locks: &[
            ("dub.lock.json", "{\"packages\": []}"),
            ("dub.selections.json", "{\"versions\": {}}"),
        ],
        module: [
            r#"dub = use_extension("@rules_dx//d:extensions.bzl", "dub")"#,
            r#"dub.lock(name = "deps", lock = "//app:dub.lock.json")"#,
        ],
    },
    Hub {
        ecosystem: Ecosystem::Fpm,
        locks: &[("fpm.lock.json", "{\"packages\": []}")],
        module: [
            r#"fpm = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")"#,
            r#"fpm.lock(name = "deps", lock = "//app:fpm.lock.json")"#,
        ],
    },
    Hub {
        ecosystem: Ecosystem::Go,
        locks: &[("go.sum", "")],
        module: [
            r#"go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")"#,
            r#"go_deps.from_file(go_mod = "//app:go.mod")"#,
        ],
    },
    Hub {
        ecosystem: Ecosystem::Hex,
        locks: &[("hex.lock.json", "{\"packages\": []}"), ("mix.lock", "%{}")],
        module: [
            r#"hex = use_extension("//elixir:extensions.bzl", "hex")"#,
            r#"hex.lock(name = "deps", lock = "//app:hex.lock.json")"#,
        ],
    },
    Hub {
        ecosystem: Ecosystem::Julia,
        locks: &[
            ("Manifest.bazel.json", "{}"),
            ("Manifest.toml", "manifest_format = \"2.1\"\n[deps]\n"),
        ],
        module: [
            r#"pkg = use_extension("@rules_julia//julia/pkg:extensions.bzl", "pkg")"#,
            r#"pkg.from_manifest(name = "deps", lockfile = "//app:Manifest.bazel.json")"#,
        ],
    },
    Hub {
        ecosystem: Ecosystem::Npm,
        locks: &[("pnpm-lock.yaml", "lockfileVersion: '9.0'\n")],
        module: [
            r#"npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")"#,
            r#"npm.npm_translate_lock(name = "deps", pnpm_lock = "//app:pnpm-lock.yaml")"#,
        ],
    },
    Hub {
        ecosystem: Ecosystem::Nuget,
        locks: &[("nuget.lock.json", "{\"packages\": []}")],
        module: [
            r#"nuget = use_extension("//csharp:extensions.bzl", "nuget")"#,
            r#"nuget.lock(name = "deps", lock = "//app:nuget.lock.json")"#,
        ],
    },
    Hub {
        ecosystem: Ecosystem::Pub,
        locks: &[("pubspec.lock", "packages: {}\n")],
        module: [
            r#"pub = use_extension("@rules_dart//dart/pub:extensions.bzl", "pub")"#,
            r#"pub.from_lock(name = "deps", lock = "//app:pubspec.lock")"#,
        ],
    },
    Hub {
        ecosystem: Ecosystem::Ruby,
        locks: &[
            ("ruby.lock.json", "{\"packages\": []}"),
            ("Gemfile.lock", ""),
        ],
        module: [
            r#"ruby = use_extension("@rules_dx//ruby:extensions.bzl", "ruby")"#,
            r#"ruby.lock(name = "deps", lock = "//app:ruby.lock.json")"#,
        ],
    },
    UV,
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
        self.set(
            &format!(
                "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"dx_crates\", cargo_lock = \"//rs:{lockfile}\", cargo_toml = \"//rs:{toml}\")\nuse_repo(crate, \"dx_crates\")\n"
            ),
            &format!("rs/{toml}"),
            manifest,
            &[(&format!("rs/{lockfile}"), lock)],
        );
    }

    pub(crate) fn hub_set(&self, hub: &Hub, manifest: &Content) {
        let locks: Vec<(String, &str)> = hub
            .locks
            .iter()
            .map(|&(name, text)| (format!("app/{name}"), text))
            .collect();
        let locks: Vec<(&str, &str)> = locks
            .iter()
            .map(|&(ref rel, text)| (rel.as_str(), text))
            .collect();
        self.set(
            &hub.module.join("\n"),
            &format!("app/{}", hub.ecosystem.manifest_name()),
            manifest,
            &locks,
        );
    }

    pub(crate) fn uv_set_below_a_directory_manifest(&self) {
        self.hub_set(&UV, &Content::Bytes(b"[project]\nname = \"app\"\n"));
        fs::create_dir_all(self.workspace.join(UV.ecosystem.manifest_name())).expect("parent");
    }

    fn set(&self, module: &str, rel: &str, manifest: &Content, locks: &[(&str, &str)]) {
        dx_test_scratch::write_file(&self.workspace, "MODULE.bazel", module);
        for &(name, text) in locks {
            dx_test_scratch::write_file(&self.workspace, name, text);
        }
        let path = self.workspace.join(rel);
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
    pub listed: RefCell<Vec<String>>,
    pub seen: RefCell<Vec<Vec<String>>>,
}

impl Released {
    pub(crate) fn new(json: &'static str, code: i32) -> Self {
        Self {
            json,
            code,
            listed: RefCell::new(Vec::new()),
            seen: RefCell::new(Vec::new()),
        }
    }
}

impl Runner for Released {
    fn run(&self, argv: &[String], _cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.seen.borrow_mut().push(argv.to_vec());
        if let Some(at) = argv.iter().position(|arg| arg == "--released") {
            fs::write(&argv[at + 1], self.json)?;
            let list = fs::read_to_string(&argv[at + 2])?;
            self.listed
                .borrow_mut()
                .extend(list.lines().map(str::to_owned));
        }
        Ok(ChildStatus::exited(self.code))
    }
}

pub(crate) fn generator_of(command: &[String]) -> Vec<String> {
    let words = command.iter().skip_while(|word| !word.starts_with("//"));
    words.cloned().collect()
}

pub(crate) fn dispatch(invocation: &Invocation, env: Env<'_>) -> i32 {
    if matches!(
        invocation.command,
        Command::Add | Command::Remove | Command::Update
    ) {
        crate::execute_update(invocation, env, &dispatch)
    } else {
        1
    }
}
