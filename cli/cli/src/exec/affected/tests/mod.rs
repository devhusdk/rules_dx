mod baselines;
mod checkpoints;
mod execution;
mod graph_store;
mod keys;
mod plans;
mod selection;
mod unverified;

use super::super::test_support::Harness;
use super::model::*;
use super::scope::*;
use super::*;
use dx_adopt::dependency_sets::Ecosystem;
use dx_output::OutputMode;
use dx_plan::args::Command;
use dx_plan::plan::registry;
use dx_plan::resolve::base::PlanError;
use dx_plan::resolve::{AspectWidening, LocalBaselineStore, WidenedScope};
use serde_json::{Value, json};
use std::path::Path;

use dx_plan::args;
use dx_plan::args::grammar;
use dx_plan::plan::managed_aspects;
use dx_plan::resolve::wrapper_probe;
use dx_plan::resolve::{PersistentGraphQuery, QueryResult};
use dx_process::Runner;
use dx_test_scratch::write;
use dx_testing::CommandExt as _;
use dx_testing::cli;
use std::fs;
use std::io::Error;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Command as Process;
use std::sync::OnceLock;

const COMMITS_ON: &str = "schema_version = 1\n[check]\ncommits = \"conventional\"\n";

const BAZEL_TOOLS: &str =
    r#"{"canonicalName":"bazel_tools","repoRuleName":"local_repository","attribute":[]}"#;

const WRAPPED_VAR: &str = "DX_AFFECTED_TESTS_WRAPPED";

const CREDENTIALS: [&str; 9] = [
    "--auth_credentials",
    "--bes_header",
    "--google_credentials",
    "--invocation_policy",
    "--remote_cache_header",
    "--remote_downloader_header",
    "--remote_exec_header",
    "--remote_header",
    "--tls_client_key",
];

const SEPARATE_VALUES: [&str; 3] = ["--build_metadata", "--invocation_id", "--remote_header"];

const OVERRIDE: &str = "module(name = \"x\")\nbazel_dep(name = \"lib\", version = \"0\")\nlocal_path_override(module_name = \"lib\", path = \"../lib\")\n";

struct GitRunner {
    bazel: RefCell<Vec<String>>,
    expressions: RefCell<Vec<String>>,
    base_repos: String,
    probes: RefCell<Vec<String>>,
    repos: String,
    wrapper_adds: RefCell<Vec<String>>,
    wrapper_startup: RefCell<Vec<String>>,
}

impl GitRunner {
    fn new(answers: &[&str]) -> Self {
        Self {
            bazel: RefCell::new(answers.iter().map(ToString::to_string).collect()),
            expressions: RefCell::new(Vec::new()),
            base_repos: BAZEL_TOOLS.to_owned(),
            probes: RefCell::new(Vec::new()),
            repos: BAZEL_TOOLS.to_owned(),
            wrapper_adds: RefCell::new(Vec::new()),
            wrapper_startup: RefCell::new(Vec::new()),
        }
    }

    fn with_repos(answers: &[&str], base: &str, head: &str) -> Self {
        Self {
            base_repos: base.to_owned(),
            repos: head.to_owned(),
            ..Self::new(answers)
        }
    }

    fn module_answer(&self, argv: &[String]) -> Option<String> {
        if argv.iter().any(|arg| arg == "dump_repo_mapping") {
            return Some("{}".to_owned());
        }
        if argv
            .last()
            .is_some_and(|expression| expression.starts_with("kind('package group'"))
        {
            return Some(String::new());
        }
        argv.iter()
            .any(|arg| arg == "show_repo")
            .then(|| self.repos.clone())
    }
}

impl QueryRunner for GitRunner {
    fn bazel_runs(&self) -> usize {
        self.expressions.borrow().len()
    }

    fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Ok(QueryResult {
            code: Some(2),
            stderr: Vec::new(),
            stdout: Vec::new(),
        })
    }

    fn effective_options(&self, argv: &[String], _cwd: &Path) -> Option<dx_bep::ParsedOptions> {
        let verb = wrapper_probe::verb_of(argv)?;
        self.probes.borrow_mut().push(verb.to_owned());
        reported_by_bazel(
            argv,
            &self.wrapper_startup.borrow(),
            &self.wrapper_adds.borrow(),
            &[],
        )
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if argv[0] == "git" {
            let out = Process::new("git")
                .args(&argv[1..])
                .current_dir(cwd)
                .run_output()?;
            return Ok(QueryResult {
                code: out.status.code(),
                stderr: out.stderr,
                stdout: out.stdout,
            });
        }
        if let Some(answer) = self.module_answer(argv) {
            return Ok(QueryResult {
                code: Some(0),
                stderr: Vec::new(),
                stdout: answer.into_bytes(),
            });
        }
        let seen = if let Some(path) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--query_file="))
        {
            fs::read_to_string(path)?
        } else {
            argv.last().cloned().unwrap_or_default()
        };
        self.expressions.borrow_mut().push(seen);
        let answer = self.bazel.borrow_mut().remove(0);
        Ok(QueryResult {
            code: Some(0),
            stderr: Vec::new(),
            stdout: answer.into_bytes(),
        })
    }
}

fn redacted_by_bazel(args: &[String]) -> Vec<String> {
    let mut next = false;
    args.iter()
        .map(|arg| {
            if core::mem::take(&mut next) {
                return "<REDACTED>".to_owned();
            }
            let equals = arg.find('=').unwrap_or(arg.len());
            if equals < arg.len() && CREDENTIALS.contains(&arg[..equals].to_lowercase().as_str()) {
                return format!("{}<REDACTED>", &arg[..=equals]);
            }
            next = CREDENTIALS.contains(&arg.as_str());
            arg.clone()
        })
        .collect()
}

fn bazel_events(
    argv: &[String],
    startup: &[String],
    adds: &[String],
    env: &[(&str, &str)],
) -> Vec<Value> {
    let mut explicit_startup: Vec<String> = argv
        .iter()
        .skip(1)
        .take_while(|arg| arg.starts_with('-'))
        .cloned()
        .collect();
    let verb = argv
        .get(explicit_startup.len().saturating_add(1))
        .cloned()
        .unwrap_or_default();
    let tail = argv
        .get(explicit_startup.len().saturating_add(2)..)
        .unwrap_or_default();
    let split = tail
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(tail.len());
    let mut options = tail[..split].to_vec();
    let mut rc = vec![
        format!("1:build=--action_env={WRAPPED_VAR}"),
        format!("1:test=--test_env={WRAPPED_VAR}"),
    ];
    let mut client_env: Vec<String> = env
        .iter()
        .map(|(name, value)| format!("--client_env={name}={value}"))
        .collect();
    for add in adds {
        if let Some(dropped) = add.strip_prefix("--drop=") {
            options.retain(|option| option != dropped);
        } else if let Some(line) = add.strip_prefix("--rc=") {
            let (section, words) = line.split_once(' ').unwrap_or((line, ""));
            rc.extend(words.split(' ').map(|word| format!("2:{section}={word}")));
        } else if let Some(var) = add.strip_prefix("--env=") {
            client_env.push(format!("--client_env={var}"));
        } else {
            options.push(add.clone());
        }
    }
    let command_of = |line: &String| {
        line.split_once('=')
            .and_then(|(source, _)| source.split_once(':'))
            .map(|(_, command)| command.to_owned())
    };
    if tail.iter().any(|arg| arg == "--nobuild") {
        rc.sort_by_key(|line| core::cmp::Reverse(command_of(line)));
    }
    let applied: Vec<String> = rc
        .iter()
        .filter_map(|line| line.split_once('='))
        .filter(|(source, _)| {
            let section = source.split(':').nth(1).unwrap_or_default();
            section == "common" || section == verb || (section == "build" && verb != "query")
        })
        .map(|(_, option)| option.to_owned())
        .collect();
    explicit_startup.extend(startup.iter().cloned());
    let mut parsed = Vec::new();
    let mut tokens = options.iter();
    while let Some(option) = tokens.next() {
        if SEPARATE_VALUES.contains(&option.as_str())
            && let Some(value) = tokens.next()
        {
            parsed.push(format!("{option}={value}"));
        } else if option.starts_with('-') {
            parsed.push(option.clone());
        }
    }
    let (starlark, command): (Vec<String>, Vec<String>) = parsed
        .iter()
        .map(|option| {
            option
                .strip_prefix("--feat=")
                .map_or_else(|| option.clone(), |value| format!("--//:feature={value}"))
        })
        .partition(|option| option.starts_with("--@") || option.starts_with("--//"));
    let mut effective = applied;
    effective.extend(command.iter().cloned());
    let starlark: Vec<Value> = starlark
        .iter()
        .filter(|form| !form.ends_with("=off"))
        .map(|form| {
            let name = form.trim_start_matches('-').split('=').next();
            json!({"combinedForm": form, "optionName": name})
        })
        .collect();
    let shown = verb != "run"
        || options
            .iter()
            .any(|option| option == "--experimental_run_bep_event_include_residue");
    let unstructured: Vec<String> = if shown {
        let mut reported = cli::strings(&[
            &verb,
            "--startup_time=1",
            "--rc_source=client",
            "--rc_source=/w/.bazelrc",
            "--default_override=0:common=--isatty=0",
        ]);
        reported.extend(rc.iter().map(|line| format!("--default_override={line}")));
        reported.push("--client_env=TERM=dumb".to_owned());
        reported.extend(client_env);
        reported.push("--client_cwd=/w".to_owned());
        let mut given = options.clone();
        given.extend(tail[split..].iter().cloned());
        reported.extend(redacted_by_bazel(&given));
        reported
    } else {
        cli::strings(&["REDACTED"])
    };
    let startup_section: Vec<Value> = explicit_startup
        .iter()
        .map(|form| json!({"combinedForm": form}))
        .collect();
    let line = |label: &str| {
        json!({
            "id": {"structuredCommandLine": {"commandLineLabel": label}},
            "structuredCommandLine": {
                "commandLineLabel": label,
                "sections": [
                    {"sectionLabel": "startup options", "optionList": {"option": startup_section}},
                    {"sectionLabel": "command options", "optionList": {"option": starlark}},
                ],
            },
        })
    };
    vec![
        json!({"id": {"started": {}}, "started": {"buildToolVersion": "9.4.0"}}),
        json!({
            "id": {"unstructuredCommandLine": {}},
            "unstructuredCommandLine": {"args": unstructured},
        }),
        json!({
            "id": {"optionsParsed": {}},
            "optionsParsed": {
                "startupOptions": explicit_startup,
                "cmdLine": effective,
                "explicitCmdLine": command,
            },
        }),
        line("original"),
        line("canonical"),
    ]
}

fn bazel_bep(
    argv: &[String],
    startup: &[String],
    adds: &[String],
    env: &[(&str, &str)],
) -> Vec<u8> {
    bazel_events(argv, startup, adds, env)
        .iter()
        .flat_map(|event| dx_bep_testing::encode_event(event).expect("options event"))
        .collect()
}

fn reported_by_bazel(
    argv: &[String],
    startup: &[String],
    adds: &[String],
    env: &[(&str, &str)],
) -> Option<dx_bep::ParsedOptions> {
    dx_bep::parsed_options(bazel_bep(argv, startup, adds, env).as_slice()).expect("parses")
}

struct Growing<'runner> {
    inner: &'runner GitRunner,
    added: core::cell::Cell<bool>,
}

impl QueryRunner for Growing<'_> {
    fn bazel_runs(&self) -> usize {
        self.inner.bazel_runs()
    }

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if argv[0] != "git" && !self.added.replace(true) {
            write(cwd, "a/late.txt", "late\n").map_err(Error::other)?;
        }
        self.inner.run_query(argv, cwd)
    }
}

struct Case<'input> {
    changed: &'input str,
    format: &'input [&'input str],
    lint: &'input [&'input str],
    scope: LintScope,
    tests: &'input [&'input str],
    typecheck: &'input [&'input str],
}

fn widened_plan(entries: &[(&str, &str)]) -> AffectedPlan {
    AffectedPlan {
        base: "1a2b3c4d5e6f7890".to_owned(),
        changed_files: vec!["core/quality/fixtures.bzl".to_owned()],
        coverage_tests: None,
        format: Vec::new(),
        generate: Vec::new(),
        graph: None,
        lint: Vec::new(),
        targets: Vec::new(),
        tests: Vec::new(),
        typecheck: Vec::new(),
        queried_bazel: false,
        unscoped: false,
        skipped_packages: Vec::new(),
        whole_repo: false,
        why: Vec::new(),
        widened: entries
            .iter()
            .map(|&(scope, reason)| WidenedScope {
                scope: scope.to_owned(),
                reason: reason.to_owned(),
                repos: Vec::new(),
            })
            .collect(),
    }
}

static BASE_REPO: OnceLock<dx_test_scratch::TempDir> = OnceLock::new();

fn base_repo() -> &'static Path {
    BASE_REPO
        .get_or_init(|| {
            let dir = dx_test_scratch::tempdir("dx-cli-base-");
            let root = dir.path();
            dx_test_git::init_main(root, root);
            write(root, "MODULE.bazel", "module(name = \"x\")\n").unwrap();
            write(root, "a/BUILD.bazel", "").unwrap();
            write(root, "a/a.txt", "a\n").unwrap();
            write(root, "a/b.txt", "b\n").unwrap();
            dx_test_git::commit_all(root, root, "base");
            drop(dx_test_git::git_ok(
                root,
                root,
                &["checkout", "--quiet", "-b", "topic"],
            ));
            dir
        })
        .path()
}

fn repo() -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("dx-cli-");
    dx_testing::copy_tree(base_repo(), dir.path());
    dir
}

fn graph() -> String {
    let rules = [
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt", "//a:b.txt", "//a:new.txt", "//a:key.txt", "//a:c.txt"]}),
        json!({"name": "//a:t", "ruleClass": "sh_test", "ruleInput": ["//a:lib"]}),
        json!({"name": "//a:m", "ruleInput": ["//a:lib"], "attribute": [{"name": "tags", "stringListValue": ["manual"]}]}),
        json!({"name": "//a:android", "ruleInput": ["@@rules_android++sdk+androidsdk//:core"]}),
        json!({"name": "//a:ruby", "ruleInput": ["@@rules_ruby++ruby+ruby_x86_64_windows//:ruby"]}),
    ];
    rules
        .iter()
        .map(|rule| json!({"type": "RULE", "rule": rule}).to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn run(root: &Path, command: Command, answers: &[&str]) -> (AffectedPlan, GitRunner) {
    run_linting(root, command, LintScope::DirectUsers, answers)
}

fn run_linting(
    root: &Path,
    command: Command,
    lint: LintScope,
    answers: &[&str],
) -> (AffectedPlan, GitRunner) {
    run_with_aspects(root, command, lint, &[], answers)
}

fn run_with_aspects(
    root: &Path,
    command: Command,
    lint: LintScope,
    aspects: &[String],
    answers: &[&str],
) -> (AffectedPlan, GitRunner) {
    run_naming(root, command, lint, aspects, &[], answers)
}

fn run_naming(
    root: &Path,
    command: Command,
    lint: LintScope,
    aspects: &[String],
    named: &[String],
    answers: &[&str],
) -> (AffectedPlan, GitRunner) {
    run_on(
        root,
        command,
        Scoping { lint, named },
        aspects,
        GitRunner::new(answers),
    )
}

fn run_on(
    root: &Path,
    command: Command,
    scoping: Scoping<'_>,
    aspects: &[String],
    runner: GitRunner,
) -> (AffectedPlan, GitRunner) {
    let base = main_baseline(root, &runner.base_repos);
    let changes = changes_since(&base, root, &runner);
    let plan = plan(command, root, &runner, &[], aspects, changes, scoping).expect("plan");
    assert!(runner.bazel.borrow().is_empty(), "unused bazel answers");
    (plan, runner)
}

fn main_baseline(workspace: &Path, repos: &str) -> Baseline {
    let prefix = dx_test_git::git_ok(workspace, workspace, &["rev-parse", "--show-prefix"]);
    let scratch = dx_test_scratch::tempdir("dx-cli-main-");
    let checkout = scratch.path().join("main");
    let target = checkout.to_string_lossy().into_owned();
    drop(dx_test_git::git_ok(
        workspace,
        workspace,
        &["worktree", "add", "--quiet", "--detach", &target, "main"],
    ));
    fs::remove_file(checkout.join(".git")).expect("worktree pointer");
    let dir = checkout.join(prefix);
    let runner = GitRunner::with_repos(&[], "", repos);
    head_state(&dir, &runner, &[], None, &ModuleInputCache::new(&dir)).expect("main state")
}

fn changes_since<'base>(base: &'base Baseline, root: &Path, runner: &GitRunner) -> Changes<'base> {
    let module_inputs = ModuleInputCache::new(root);
    let head = head_state(root, runner, &[], Some(base), &module_inputs).expect("head state");
    Changes {
        base: "main".to_owned(),
        comparison: compare(base, &head, root, &module_inputs),
        module_inputs,
        previous: Some(base),
    }
}

fn seed_baseline(root: &Path, invocation: &Invocation) {
    LocalBaselineStore::new(root)
        .save(
            &baseline_key_of(invocation),
            &main_baseline(root, BAZEL_TOOLS).encode(),
        )
        .expect("seed baseline");
}

fn commits_repo(subject: &str) -> dx_test_scratch::TempDir {
    let dir = repo();
    let root = dir.path();
    drop(dx_test_git::git_ok(
        root,
        root,
        &["checkout", "--quiet", "main"],
    ));
    write(root, "dx.toml", COMMITS_ON).unwrap();
    dx_test_git::commit_all(root, root, "chore: config");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["checkout", "--quiet", "-B", "topic"],
    ));
    drop(dx_test_git::git_ok(
        root,
        root,
        &["commit", "--quiet", "--allow-empty", "-m", subject],
    ));
    dir
}

fn empty_exit(root: &Path, words: &[&str]) -> (i32, String, String) {
    let (plan, _) = run(root, Command::Check, &[]);
    assert!(plan.empty());
    let invocation = args::parse(&cli::strings(words)).expect("parses");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = finished_empty(
        &invocation,
        &plan,
        (Some("main".to_owned()), root),
        &mut out,
        &mut err,
    );
    (
        code,
        String::from_utf8(out).expect("utf8"),
        String::from_utf8(err).expect("utf8"),
    )
}

fn deploy_graph(ship_tags: &[&str]) -> String {
    [
        json!({"name": "//a:ship", "ruleClass": "deployment", "ruleInput": ["//a:lib"], "attribute": [{"name": "tags", "stringListValue": ship_tags}]}),
        json!({"name": "//a:stage", "ruleClass": "deployment", "ruleInput": ["//a:lib"], "attribute": [{"name": "tags", "stringListValue": ["manual"]}]}),
    ]
    .iter()
    .map(|rule| json!({"type": "RULE", "rule": rule}).to_string())
    .collect::<Vec<_>>()
    .join("\n")
}

fn fixture_repo() -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("dx-cli-");
    let root = dir.path();
    dx_test_git::init_main(root, root);
    write(root, "MODULE.bazel", "module(name = \"rules_dx\")\n").unwrap();
    write(
        root,
        ".bazelignore",
        "go/tests/consumer\nlua/tests/consumer\n",
    )
    .unwrap();
    for lang in ["go", "lua"] {
        write(root, &format!("{lang}/lang.json"), "{}\n").unwrap();
        write(root, &format!("{lang}/tests/consumer/BUILD.bazel"), "").unwrap();
    }
    write(root, "lua/tests/consumer/hello.lua", "print(1)\n").unwrap();
    write(root, "tools/testing/consumer/BUILD.bazel", "").unwrap();
    dx_test_git::commit_all(root, root, "base");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["checkout", "--quiet", "-b", "topic"],
    ));
    dir
}

fn fixture_graph(snapshots: bool) -> String {
    let fixtures = "@dx_consumer_fixtures//";
    let snapshot = |file: &str| {
        if snapshots {
            vec![format!("{fixtures}:{file}")]
        } else {
            Vec::new()
        }
    };
    let rules = [
        json!({"name": "//tools/testing/consumer:go_consumer_test", "ruleClass": "rust_test", "ruleInput": snapshot("go.json")}),
        json!({"name": "//tools/testing/consumer:lua_consumer_test", "ruleClass": "rust_test", "ruleInput": snapshot("lua.json")}),
        json!({"name": "//tools/testing/consumer:in_graph_guard_test", "ruleClass": "rust_test", "ruleInput": snapshot("consumer.json")}),
        json!({"name": "//tools/testing/consumer:lib_test", "ruleClass": "rust_test", "ruleInput": []}),
    ];
    rules
        .iter()
        .map(|rule| json!({"type": "RULE", "rule": rule}).to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn rules_graph(rules: &[Value]) -> String {
    rules
        .iter()
        .map(|rule| json!({"type": "RULE", "rule": rule}).to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn quality_graph() -> String {
    rules_graph(&[
        json!({"name": "//lib:shared", "ruleClass": "rust_library", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//lib:shared_test", "ruleClass": "rust_test", "ruleInput": ["//lib:shared"],
            "attribute": [{"name": "crate", "stringValue": "//lib:shared"}]}),
        json!({"name": "//app:leaf", "ruleClass": "rust_library",
            "ruleInput": ["//a:b.txt", "//lib:shared"]}),
        json!({"name": "//app:leaf_test", "ruleClass": "rust_test", "ruleInput": ["//app:leaf"],
            "attribute": [{"name": "crate", "stringValue": "//app:leaf"}]}),
        json!({"name": "//app:bin", "ruleClass": "rust_binary", "ruleInput": ["//app:leaf"]}),
        json!({"name": "//app:srcs", "ruleClass": "filegroup",
            "ruleInput": ["//a:a.txt", "//a:b.txt"]}),
        json!({"name": "//docs:api", "ruleClass": "starlark_doc_extract", "ruleInput": ["//app:srcs"]}),
        json!({"name": "//app:stamp", "ruleClass": "genrule", "ruleInput": ["//app:srcs"]}),
        json!({"name": "//app:stamp_test", "ruleClass": "sh_test", "ruleInput": ["//app:stamp"]}),
        json!({"name": "//app:suite", "ruleClass": "test_suite", "ruleInput": ["//app:leaf_test"]}),
    ])
}

fn cargo_lock(serde: &str) -> String {
    format!(
        "version = 3\n\n[[package]]\nname = \"serde\"\nversion = \"{serde}\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n"
    )
}

fn crates_hub(serde: &str) -> String {
    json!({
        "canonicalName": "rules_rs++crate+crates",
        "repoRuleName": "crates_hub",
        "attribute": [{"name": "serde", "type": "STRING", "stringValue": serde}],
    })
    .to_string()
}

fn bumped_cargo_lock() -> (dx_test_scratch::TempDir, &'static str) {
    let dir = repo();
    let root = dir.path();
    let lock = Ecosystem::Cargo.lockfiles()[0].as_str();
    write(
        root,
        "MODULE.bazel",
        &format!(
            "bazel_dep(name = \"rules_rs\", version = \"1.0\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(cargo_lock = \"//:{lock}\")\n"
        ),
    ).unwrap();
    let rules_rs = "module(name = \"rules_rs\")\n";
    let hash = dx_digest::sha256_hex(rules_rs.as_bytes());
    write(
        root,
        &format!("cache/content_addressable/sha256/{hash}/file"),
        rules_rs,
    )
    .unwrap();
    write(
        root,
        ".bazelrc",
        &format!("common --repository_cache={}/cache\n", root.display()),
    )
    .unwrap();
    write(
        root,
        "MODULE.bazel.lock",
        &json!({"registryFileHashes": {"https://bcr.bazel.build/modules/rules_rs/1.0/MODULE.bazel": hash}}).to_string(),
    )
    .unwrap();
    write(root, lock, &cargo_lock("1.0.1")).unwrap();
    dx_test_git::commit_all(root, root, "crates");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["branch", "--force", "main"],
    ));
    write(root, lock, &cargo_lock("1.0.2")).unwrap();
    (dir, lock)
}

fn drive(root: &Path, words: &[&str], answers: &[&str]) -> (i32, Vec<Value>, usize) {
    let invocation = args::parse(&cli::strings(words)).expect("parses");
    seed_baseline(root, &invocation);
    let mut padded = answers.to_vec();
    padded.extend(["", "", "", "", "", "", "", ""]);
    let query = GitRunner::new(&padded);
    let harness = Harness::new("plan-only");
    let runner = harness.runner();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = execute_affected(
        &invocation,
        Env {
            workspace: root,
            runner: &runner,
            query_runner: &query,
            temp_dir: &harness.temp,
            pid: 1,
            nonce: 1,
            out: &mut out,
            err: &mut err,
            ci: false,
            audit_today: None,
            actions: &harness.actions,
            proc_root: &harness.proc_root,
            edit_commit_json: None,
        },
    );
    let events = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("json event"))
        .collect();
    let runs = runner.build_argv.borrow().len();
    (code, events, runs)
}

fn plan_only_matches_the_started_event_of_the_build(
    root: &Path,
    command: &str,
    answers: &[&str],
) -> usize {
    let listed = ["--affected", "--output=json"];
    let old = [command, listed[0], listed[1], "--", "--nobuild"];
    let new = [command, listed[0], listed[1], "--plan-only"];
    let (_, built, _) = drive(root, &old, answers);
    let (code, planned, runs) = drive(root, &new, answers);
    assert_eq!(code, 0i32);
    assert_eq!(runs, 0, "plan-only must not invoke the build tool");
    assert_eq!(planned.first(), built.first(), "{command}");
    assert_eq!(
        planned.last().and_then(|event| event["event"].as_str()),
        Some("command_finished")
    );
    assert_eq!(planned.len(), 2);
    assert!(planned[0]["affected"].is_object());
    runs
}

fn nested_repo(module: &str) -> (dx_test_scratch::TempDir, PathBuf) {
    let dir = dx_test_scratch::tempdir("dx-cli-");
    let root = dir.path();
    dx_test_git::init_main(root, root);
    write(root, "sub/MODULE.bazel", module).unwrap();
    write(root, "sub/a/BUILD.bazel", "").unwrap();
    write(root, "sub/a/a.txt", "a\n").unwrap();
    write(root, "frontend/x.ts", "x\n").unwrap();
    write(root, "lib/MODULE.bazel", "module(name = \"lib\")\n").unwrap();
    write(root, "lib/l.txt", "l\n").unwrap();
    dx_test_git::commit_all(root, root, "base");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["checkout", "--quiet", "-b", "topic"],
    ));
    let workspace = root.join("sub");
    (dir, workspace)
}
