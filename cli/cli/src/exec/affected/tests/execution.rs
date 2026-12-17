use super::*;
use alloc::collections::BTreeSet;

#[test]
fn widened_aspects_keep_only_those_the_command_applies() {
    let first = |command| {
        registry::command_aspect_labels(command)
            .into_iter()
            .next()
            .expect("command applies aspects")
    };
    let (lint, format, docs, coverage) = (
        first(Command::Lint),
        first(Command::Format),
        first(Command::Docs),
        first(Command::Coverage),
    );
    let [env, codegen] = managed_aspects();
    let foreign = "//lint:aspect.bzl%lint_aspect".to_owned();
    let widening = |aspects: &[&String]| AspectWidening {
        reason: "aspect input core/shared.bzl".to_owned(),
        aspects: aspects.iter().map(|label| (*label).clone()).collect(),
    };
    let all = widening(&[&lint, &format, &docs, &coverage, &env, &codegen, &foreign]);
    let cases = [
        (Command::Lint, vec![widening(&[&lint, &foreign])]),
        (Command::Format, vec![widening(&[&format, &foreign])]),
        (Command::Check, vec![widening(&[&lint, &format, &foreign])]),
        (Command::Docs, vec![widening(&[&docs, &foreign])]),
        (Command::Coverage, vec![widening(&[&coverage, &foreign])]),
        (Command::Test, vec![]),
    ];
    assert!(runs_aspects(Command::Coverage));
    for (command, kept) in cases {
        assert_eq!(
            aspects_run_by(command, vec![all.clone()]),
            kept,
            "{command:?}"
        );
    }
    for command in [Command::Lint, Command::Check] {
        assert_eq!(
            aspects_run_by(command, vec![widening(&[&docs, &env, &codegen])]),
            [],
            "{command:?}"
        );
    }
}

#[test]
fn aspects_a_command_does_not_apply_do_not_widen_it_but_its_own_still_do() {
    let rust_lint = "@rules_dx//rust/private/quality:rust.bzl%real_rust_lint_aspect";
    let env = dx_env_plan::aspect_label("rules_dx");
    let env_file = env
        .strip_prefix("@rules_dx//")
        .and_then(|rest| rest.split_once('%'))
        .map(|(file, _)| file.replacen(':', "/", 1))
        .expect("env aspect label");
    let rust = vec!["//rs:lib"];
    let cases: [(&str, Vec<&str>, Vec<WidenedScope>); 2] = [
        (
            "core/shared.bzl",
            rust.clone(),
            vec![WidenedScope {
                scope: "kind('^(rust_library) rule$', //...)".to_owned(),
                reason: "aspect input core/shared.bzl".to_owned(),
                repos: Vec::new(),
            }],
        ),
        ("core/env_only.bzl", Vec::new(), Vec::new()),
    ];
    for (changed, selected, widened) in cases {
        let dir = repo();
        let root = dir.path();
        write(root, "MODULE.bazel", "module(name = \"rules_dx\")\n").unwrap();
        write(
            root,
            "rust/private/quality/rust.bzl",
            "load(\"//core:shared.bzl\", \"S\")\n",
        )
        .unwrap();
        write(
            root,
            &env_file,
            "load(\"//core:shared.bzl\", \"S\")\nload(\"//core:env_only.bzl\", \"E\")\n",
        )
        .unwrap();
        write(root, "core/shared.bzl", "S = 1\n").unwrap();
        write(root, "core/env_only.bzl", "E = 1\n").unwrap();
        dx_test_git::commit_all(root, root, "aspects");
        drop(dx_test_git::git_ok(
            root,
            root,
            &["branch", "--force", "main"],
        ));
        write(root, changed, "CHANGED = 1\n").unwrap();
        let graph = rules_graph(&[
            json!({"name": "//rs:lib", "ruleClass": "rust_library", "ruleInput": ["//rs:lib.rs"]}),
            json!({"name": "//py:lib", "ruleClass": "py_library", "ruleInput": ["//py:a.py"]}),
        ]);
        let aspects = [rust_lint.to_owned(), env.clone()];
        for command in [Command::Lint, Command::Check] {
            let answers: &[&str] = if selected.is_empty() { &[] } else { &[&graph] };
            let plan = run_with_aspects(root, command, LintScope::DirectUsers, &aspects, answers).0;
            assert!(!plan.whole_repo, "{changed} {command:?}");
            assert_eq!(plan.targets, selected, "{changed} {command:?}");
            assert_eq!(plan.widened, widened, "{changed} {command:?}");
        }
    }
}

#[test]
fn check_widened_to_everything_keeps_every_quality_phase_repo_wide() {
    let dir = repo();
    write(dir.path(), ".bazelversion", "9.0.0\n").unwrap();
    let (plan, _) = run(dir.path(), Command::Check, &[&graph()]);
    assert_eq!(
        plan.targets,
        ["//a:android", "//a:lib", "//a:ruby", "//a:t"]
    );
    assert_eq!(plan.tests, ["//a:t"]);
    assert_eq!(plan.generate, ["//..."]);
    assert_eq!(plan.format, ["//..."]);
    assert_eq!(plan.lint, ["//..."]);
    assert_eq!(plan.typecheck, ["//..."]);
}

#[test]
fn json_reports_whole_repo_only_when_every_target_is_selected() {
    let dir = repo();
    write(dir.path(), ".bazelversion", "9.0.0\n").unwrap();
    for command in [Command::Check, Command::Build] {
        let (plan, _) = run(dir.path(), command, &[&graph()]);
        assert_eq!(plan.json(command)["whole_repo"], json!(true), "{command:?}");
    }
    let (mut plan, _) = run(dir.path(), Command::Check, &[&graph()]);
    narrow_to_scope(&mut plan, &["//a/...".to_owned()]);
    assert_eq!(plan.json(Command::Check)["whole_repo"], json!(false));
    let dir_3 = repo();
    write(dir_3.path(), "a/a.txt", "changed\n").unwrap();
    let (plan_3, _) = run(dir_3.path(), Command::Check, &[&graph()]);
    assert_eq!(plan_3.json(Command::Check)["whole_repo"], json!(false));
}

#[test]
fn a_file_added_during_the_graph_query_stays_out_of_the_check_phase_key() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["check", "--affected"])).expect("parses");
    seed_baseline(dir.path(), &invocation);
    let git = GitRunner::new(&[&graph()]);
    let growing = Growing {
        inner: &git,
        added: core::cell::Cell::new(false),
    };
    let _files = dx_adopt::FileSnapshot::begin();
    let resolve = |runner: &dyn QueryRunner| {
        let cached = PersistentGraphQuery::new(runner);
        resolve_plan(&invocation, dir.path(), &cached, &mut Vec::new(), false)
            .expect("plan")
            .0
            .json(Command::Check)
    };
    assert_eq!(resolve(&growing)["resolved_by"], json!("bazel"));
    assert!(dir.path().join("a/late.txt").is_file());
    assert_eq!(resolve(&git)["resolved_by"], json!("files"));
    assert_eq!(git.expressions.borrow().len(), 1);
}

#[test]
fn only_a_whole_repo_plan_on_a_small_heap_discards_the_analysis_state_between_phases() {
    let discards = |plan: &AffectedPlan, root: &Path, max_heap: &str| {
        let mut next = args::parse(&cli::strings(&["check"])).expect("parses");
        let query = dx_cli_testing::ScriptQuery::default();
        query.script_info(max_heap);
        scope_handoff(&mut next, plan, None, root, &query);
        next.raw_bazel_options()
            .iter()
            .any(|option| option == "--notrack_incremental_state")
    };
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let (narrow, _) = run(dir.path(), Command::Check, &[&graph()]);
    assert!(!discards(&narrow, dir.path(), "8000MB\n"));
    let dir_2 = repo();
    write(dir_2.path(), ".bazelversion", "9.0.0\n").unwrap();
    let (whole, _) = run(dir_2.path(), Command::Check, &[&graph()]);
    assert!(whole.whole_repo);
    assert!(discards(&whole, dir_2.path(), "8000MB\n"));
    assert!(discards(&whole, dir_2.path(), ""));
    assert!(!discards(&whole, dir_2.path(), "64000MB\n"));
}

#[test]
fn a_cached_rule_graph_resolves_from_files_and_a_miss_from_bazel() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    seed_baseline(dir.path(), &invocation);
    let runner = GitRunner::new(&[&graph()]);
    let cached = PersistentGraphQuery::new(&runner);
    let resolve = || {
        resolve_plan(&invocation, dir.path(), &cached, &mut Vec::new(), false)
            .expect("plan")
            .0
            .json(Command::Test)
    };
    let cold = resolve();
    assert_eq!(cold["resolved_by"], json!("bazel"));
    let warm = resolve();
    assert_eq!(warm["resolved_by"], json!("files"));
    assert_eq!(warm["targets"], cold["targets"]);
    assert_eq!(runner.expressions.borrow().len(), 1);
}

#[test]
fn a_green_run_saves_its_rule_graph_and_the_next_run_queries_only_the_changed_package() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = GitRunner::new(&[&graph(), &graph()]);
    let resolve = || {
        let cached = PersistentGraphQuery::new(&runner);
        let (plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        save_baseline(0, pending, &RunRecord::default(), &mut Vec::new());
        plan.json(Command::Test)
    };
    let first = resolve();
    write(root, "a/new.txt", "new\n").unwrap();
    let second = resolve();
    assert_eq!(
        *runner.expressions.borrow(),
        [
            "let graph = deps(//...) in kind('rule', $graph) + buildfiles($graph)",
            "let graph = deps(siblings(\"//a:BUILD.bazel\")) in kind('rule', $graph) + buildfiles($graph)"
        ]
    );
    assert_eq!(second["targets"], first["targets"]);
}

#[test]
fn a_run_over_a_baseline_without_rule_digests_stores_them() {
    let dir = repo();
    let root = dir.path();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = GitRunner::new(&[&graph()]);
    let cached = PersistentGraphQuery::new(&runner);
    let (_plan, pending) =
        resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
    save_baseline(0, pending, &RunRecord::default(), &mut Vec::new());
    let blob = LocalBaselineStore::new(root)
        .load(&baseline_key_of(&invocation))
        .expect("loads")
        .expect("saved");
    assert!(Baseline::decode(&blob).expect("decodes").rules.is_some());
}

struct Housed<'runner> {
    inner: &'runner GitRunner,
    output_base: Option<&'runner Path>,
}

impl QueryRunner for Housed<'_> {
    fn bazel_runs(&self) -> usize {
        self.inner.bazel_runs()
    }

    fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Ok(match self.output_base {
            Some(base) => QueryResult {
                code: Some(0),
                stderr: Vec::new(),
                stdout: format!("{}\n", base.display()).into_bytes(),
            },
            None => QueryResult {
                code: Some(2),
                stderr: Vec::new(),
                stdout: Vec::new(),
            },
        })
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_query(argv, cwd)
    }
}

#[test]
fn a_saved_baseline_keeps_the_watch_table_of_the_output_base_and_of_earlier_runs() {
    let output_base = dx_test_scratch::tempdir("dx-cli-fetched-");
    write(
        output_base.path(),
        "external/@+new+repo.marker",
        "abc\nFILE:@@//new.txt 0\n",
    )
    .unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    let table = |json: Value| -> Option<WatchTable> {
        Some(serde_json::from_value(json).expect("watch table"))
    };
    let new_row = serde_json::json!({
        "live": ["+new+repo"],
        "recorded": {"+new+repo": [["new.txt", "File"]]},
    });
    let both = serde_json::json!({
        "live": ["+new+repo", "+old+repo"],
        "recorded": {
            "+new+repo": [["new.txt", "File"]],
            "+old+repo": [["old.txt", "File"]],
        },
    });
    let old_row = serde_json::json!({
        "live": ["+old+repo"],
        "recorded": {"+old+repo": [["old.txt", "File"]]},
    });
    for (earlier, housed, saved) in [
        (None, true, table(new_row)),
        (Some(table(old_row)), true, table(both)),
        (Some(None), true, None),
        (None, false, None),
    ] {
        let dir = repo();
        let root = dir.path();
        if let Some(fetched) = &earlier {
            let mut base = main_baseline(root, BAZEL_TOOLS);
            base.fetched.clone_from(fetched);
            LocalBaselineStore::new(root)
                .save(&baseline_key_of(&invocation), &base.encode())
                .expect("seed baseline");
        }
        let git = GitRunner::new(&[&graph()]);
        let runner = Housed {
            inner: &git,
            output_base: housed.then(|| output_base.path()),
        };
        let cached = PersistentGraphQuery::new(&runner);
        let (_plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        save_baseline(
            0,
            after_build(pending, &invocation, root, &cached),
            &RunRecord::default(),
            &mut Vec::new(),
        );
        let blob = LocalBaselineStore::new(root)
            .load(&baseline_key_of(&invocation))
            .expect("loads")
            .expect("saved");
        assert_eq!(
            Baseline::decode(&blob)
                .expect("decodes")
                .fetched
                .filter(|kept| !kept.is_partial()),
            saved,
            "{earlier:?} housed={housed}"
        );
    }
}

#[test]
fn a_run_that_builds_nothing_saves_the_watch_table_of_the_output_base_without_an_earlier_one() {
    let output_base = dx_test_scratch::tempdir("dx-cli-fetched-empty-");
    write(
        output_base.path(),
        "external/@+new+repo.marker",
        "abc\nFILE:@@//new.txt 0\n",
    )
    .unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    let table = |json: Value| -> Option<WatchTable> {
        Some(serde_json::from_value(json).expect("watch table"))
    };
    let old_row = serde_json::json!({
        "live": ["+old+repo"],
        "recorded": {"+old+repo": [["old.txt", "File"]]},
    });
    let new_row = serde_json::json!({
        "live": ["+new+repo"],
        "recorded": {"+new+repo": [["new.txt", "File"]]},
    });
    for (earlier, saved) in [
        (None, table(new_row)),
        (table(old_row.clone()), table(old_row)),
    ] {
        let dir = repo();
        let root = dir.path();
        if let Some(fetched) = &earlier {
            let mut base = main_baseline(root, BAZEL_TOOLS);
            base.fetched = Some(fetched.clone());
            LocalBaselineStore::new(root)
                .save(&baseline_key_of(&invocation), &base.encode())
                .expect("seed baseline");
        }
        let git = GitRunner::new(&[&graph()]);
        let runner = Housed {
            inner: &git,
            output_base: Some(output_base.path()),
        };
        let cached = PersistentGraphQuery::new(&runner);
        let (_plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        save_baseline(
            0,
            after_empty_plan(pending, &invocation, root, &cached),
            &RunRecord::default(),
            &mut Vec::new(),
        );
        let blob = LocalBaselineStore::new(root)
            .load(&baseline_key_of(&invocation))
            .expect("loads")
            .expect("saved");
        assert_eq!(
            Baseline::decode(&blob).expect("decodes").fetched,
            saved,
            "{earlier:?}"
        );
    }
}

#[test]
fn a_saved_baseline_leaves_out_an_unreadable_repo_the_module_graph_no_longer_defines() {
    let output_base = dx_test_scratch::tempdir("dx-cli-fetched-undefined-");
    for repo in ["+gone+repo", "+kept+repo"] {
        write(
            output_base.path(),
            &format!("external/{repo}/BUILD.bazel"),
            "",
        )
        .unwrap();
    }
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    let repos = format!(
        "{BAZEL_TOOLS}\n{}",
        r#"{"canonicalName":"+kept+repo","repoRuleName":"local_repository","attribute":[]}"#
    );
    let both: WatchTable =
        serde_json::from_value(serde_json::json!({"opaque": ["+gone+repo", "+kept+repo"]}))
            .expect("table");
    let expected: WatchTable =
        serde_json::from_value(serde_json::json!({"opaque": ["+kept+repo"]})).expect("table");
    for earlier in [None, Some(both)] {
        let dir = repo();
        let root = dir.path();
        let built = earlier.is_none();
        if let Some(fetched) = earlier {
            let mut base = main_baseline(root, &repos);
            base.fetched = Some(fetched);
            LocalBaselineStore::new(root)
                .save(&baseline_key_of(&invocation), &base.encode())
                .expect("seed baseline");
        }
        let git = GitRunner::with_repos(&[&graph()], &repos, &repos);
        let runner = Housed {
            inner: &git,
            output_base: Some(output_base.path()),
        };
        let cached = PersistentGraphQuery::new(&runner);
        let (_plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        let pending = if built {
            after_build(pending, &invocation, root, &cached)
        } else {
            after_empty_plan(pending, &invocation, root, &cached)
        };
        save_baseline(0, pending, &RunRecord::default(), &mut Vec::new());
        let blob = LocalBaselineStore::new(root)
            .load(&baseline_key_of(&invocation))
            .expect("loads")
            .expect("saved");
        assert_eq!(
            Baseline::decode(&blob).expect("decodes").fetched,
            Some(expected.clone()),
            "built={built}"
        );
    }
}

#[test]
fn the_save_after_the_build_keeps_the_watch_table_a_phase_checkpoint_saved_before_it() {
    let output_base = dx_test_scratch::tempdir("dx-cli-fetched-checkpoint-");
    let invocation = args::parse(&cli::strings(&["check", "--affected"])).expect("parses");
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let git = GitRunner::new(&[&graph(), &graph()]);
    let runner = Housed {
        inner: &git,
        output_base: Some(output_base.path()),
    };
    let cached = PersistentGraphQuery::new(&runner);
    let (_plan, pending) =
        resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
    let mut pending = pending.expect("head state");
    pending.selected = Unverified::from([(TESTS.to_owned(), vec!["//a:t".to_owned()])]);
    checkpoint(
        &mut pending,
        "test",
        &RunRecord::default(),
        &invocation,
        root,
        &cached,
        &mut Vec::new(),
    );
    write(
        output_base.path(),
        "external/@+built+repo.marker",
        "abc\nFILE:@@//built.txt 0\n",
    )
    .unwrap();
    save_baseline(
        1,
        after_build(Some(pending), &invocation, root, &cached),
        &RunRecord::default(),
        &mut Vec::new(),
    );
    let blob = LocalBaselineStore::new(root)
        .load(&baseline_key_of(&invocation))
        .expect("loads")
        .expect("saved");
    let fetched = Baseline::decode(&blob).expect("decodes").fetched;
    let expected: WatchTable = serde_json::from_value(serde_json::json!({
        "live": ["+built+repo"],
        "recorded": {"+built+repo": [["built.txt", "File"]]},
    }))
    .expect("watch table");
    assert_eq!(fetched, Some(expected));
}

#[test]
fn a_run_stopped_after_a_phase_checkpoint_leaves_the_next_run_to_find_the_repos_an_edit_reaches() {
    let output_base = dx_test_scratch::tempdir("dx-cli-fetched-stopped-");
    write(
        output_base.path(),
        "external/@+watch+repo.marker",
        "abc\nFILE:@@//a/w.txt 0\n",
    )
    .unwrap();
    let invocation = args::parse(&cli::strings(&["check", "--affected"])).expect("parses");
    let dir = repo();
    let root = dir.path();
    write(root, "a/w.txt", "read by a repo\n").unwrap();
    let graph = rules_graph(&[
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:w", "ruleInput": ["@@+watch+repo//:w"]}),
    ]);
    let plan_with = |answers: &[&str]| {
        let git = GitRunner::new(answers);
        let runner = Housed {
            inner: &git,
            output_base: Some(output_base.path()),
        };
        let cached = PersistentGraphQuery::new(&runner);
        resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan")
    };
    {
        let git = GitRunner::new(&[&graph, &graph, &graph]);
        let runner = Housed {
            inner: &git,
            output_base: Some(output_base.path()),
        };
        let cached = PersistentGraphQuery::new(&runner);
        let (_plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        let mut pending = pending.expect("head state");
        pending.selected = Unverified::default();
        checkpoint(
            &mut pending,
            "build",
            &RunRecord::default(),
            &invocation,
            root,
            &cached,
            &mut Vec::new(),
        );
    }
    write(root, "a/w.txt", "edited\n").unwrap();
    let (plan, _pending) = plan_with(&[&graph, &graph, &graph]);
    assert!(
        plan.targets.contains(&"//a:w".to_owned()),
        "{:?}",
        plan.targets
    );
}

struct Enved<'runner> {
    inner: &'runner dyn QueryRunner,
    env: &'runner [(&'runner str, &'runner str)],
}

impl QueryRunner for Enved<'_> {
    fn bazel_runs(&self) -> usize {
        self.inner.bazel_runs()
    }

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_query(argv, cwd)
    }

    fn client_env(&self) -> ClientEnv {
        ClientEnv::new(
            self.env
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
        )
    }
}

#[test]
fn a_repo_rule_that_reads_an_env_var_selects_its_dependents_once_the_value_changes() {
    let output_base = dx_test_scratch::tempdir("dx-cli-fetched-env-");
    write(
        output_base.path(),
        "external/@+cc+repo.marker",
        "abc\nENV:DX_TEST_CC gcc\n",
    )
    .unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    let dir = repo();
    let root = dir.path();
    let repos = format!(
        "{BAZEL_TOOLS}\n{}",
        r#"{"canonicalName":"+cc+repo","repoRuleName":"cc_autoconf","attribute":[]}"#
    );
    let graph = rules_graph(&[
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:cc", "ruleInput": ["@@+cc+repo//:cc"]}),
    ]);
    let run = |cc: &str| {
        let git = GitRunner::with_repos(&[&graph, &graph, &graph], &repos, &repos);
        let housed = Housed {
            inner: &git,
            output_base: Some(output_base.path()),
        };
        let env = [("DX_TEST_CC", cc)];
        let runner = Enved {
            inner: &housed,
            env: &env,
        };
        let cached = PersistentGraphQuery::new(&runner);
        let (plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        save_baseline(
            0,
            after_build(pending, &invocation, root, &cached),
            &RunRecord::default(),
            &mut Vec::new(),
        );
        plan.json(Command::Test)
    };
    let _whole = run("gcc");
    let same = run("gcc");
    assert_eq!(same["widened"], json!([]), "{same}");
    assert_eq!(same["targets"], json!([]), "{same}");
    let changed = run("clang");
    let widened = changed["widened"].as_array().expect("widened");
    assert!(
        widened.contains(&json!({
            "reason": "changed external repos",
            "repos": ["@@+cc+repo"],
            "scope": "rdeps(//..., @@+cc+repo)",
        })),
        "{changed}"
    );
}

#[test]
fn an_unreadable_repo_the_build_fetched_still_answers_for_the_env_it_read() {
    let output_base = dx_test_scratch::tempdir("dx-cli-fetched-opaque-env-");
    write(
        output_base.path(),
        "external/@+cc+repo.marker",
        "abc\nENV:DX_TEST_CC gcc\n",
    )
    .unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    let dir = repo();
    let root = dir.path();
    let repos = format!(
        "{BAZEL_TOOLS}\n{}\n{}",
        r#"{"canonicalName":"+cc+repo","repoRuleName":"cc_autoconf","attribute":[]}"#,
        r#"{"canonicalName":"+odd+repo","repoRuleName":"odd_autoconf","attribute":[]}"#
    );
    let graph = rules_graph(&[
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:cc", "ruleInput": ["@@+cc+repo//:cc"]}),
        json!({"name": "//a:odd", "ruleInput": ["@@+odd+repo//:odd"]}),
    ]);
    let run = |odd: &str| {
        let git = GitRunner::with_repos(&[&graph, &graph, &graph], &repos, &repos);
        let housed = Housed {
            inner: &git,
            output_base: Some(output_base.path()),
        };
        let env = [("DX_TEST_CC", "gcc"), ("DX_TEST_ODD", odd)];
        let runner = Enved {
            inner: &housed,
            env: &env,
        };
        let cached = PersistentGraphQuery::new(&runner);
        let (plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        save_baseline(
            0,
            after_build(pending, &invocation, root, &cached),
            &RunRecord::default(),
            &mut Vec::new(),
        );
        plan.json(Command::Test)
    };
    let _whole = run("a");
    write(
        output_base.path(),
        "external/@+odd+repo.marker",
        "abc\nNEVER_SEEN:x 1\nENV:DX_TEST_ODD a\n",
    )
    .unwrap();
    let _fetched = run("a");
    let changed = run("b");
    let widened = changed["widened"].as_array().expect("widened");
    assert!(
        widened.iter().any(|entry| {
            entry["reason"] == "changed external repos"
                && entry["repos"]
                    .as_array()
                    .is_some_and(|repos| repos.contains(&json!("@@+odd+repo")))
        }),
        "{changed}"
    );
}

#[derive(Clone, Copy)]
enum Ending {
    Saved,
    Stopped,
    Unsaved,
}

#[test]
fn an_env_change_after_a_run_stopped_at_a_checkpoint_selects_the_repos_that_read_it() {
    let output_base = dx_test_scratch::tempdir("dx-cli-fetched-env-stopped-");
    write(
        output_base.path(),
        "external/@+cc+repo.marker",
        "abc\nENV:DX_TEST_CC gcc\n",
    )
    .unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    let dir = repo();
    let root = dir.path();
    let repos = format!(
        "{BAZEL_TOOLS}\n{}\n{}",
        r#"{"canonicalName":"+cc+repo","repoRuleName":"cc_autoconf","attribute":[]}"#,
        r#"{"canonicalName":"+late+repo","repoRuleName":"late_autoconf","attribute":[]}"#
    );
    let graph = rules_graph(&[
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:cc", "ruleInput": ["@@+cc+repo//:cc"]}),
        json!({"name": "//a:late", "ruleInput": ["@@+late+repo//:late"]}),
    ]);
    let run = |env: &[(&str, &str)], ending: Ending| {
        let git = GitRunner::with_repos(&[&graph, &graph, &graph], &repos, &repos);
        let housed = Housed {
            inner: &git,
            output_base: Some(output_base.path()),
        };
        let runner = Enved {
            inner: &housed,
            env,
        };
        let cached = PersistentGraphQuery::new(&runner);
        let (plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        match ending {
            Ending::Saved => save_baseline(
                0,
                after_build(pending, &invocation, root, &cached),
                &RunRecord::default(),
                &mut Vec::new(),
            ),
            Ending::Stopped => checkpoint(
                &mut pending.expect("head state"),
                "build",
                &RunRecord::default(),
                &invocation,
                root,
                &cached,
                &mut Vec::new(),
            ),
            Ending::Unsaved => {}
        }
        plan.json(Command::Test)
    };
    let changed_repos = |plan: &Value| -> BTreeSet<String> {
        plan["widened"]
            .as_array()
            .expect("widened")
            .iter()
            .filter(|entry| entry["reason"] == "changed external repos")
            .flat_map(|entry| entry["repos"].as_array().expect("repos").iter())
            .map(|repo| repo.as_str().expect("repo").to_owned())
            .collect()
    };
    let gcc = [("DX_TEST_CC", "gcc"), ("DX_TEST_LATE", "a")];
    let _whole = run(&gcc, Ending::Saved);
    let _stopped = run(&gcc, Ending::Stopped);
    write(
        output_base.path(),
        "external/@+late+repo.marker",
        "abc\nENV:DX_TEST_LATE a\n",
    )
    .unwrap();
    let same = run(&gcc, Ending::Unsaved);
    assert_eq!(changed_repos(&same), BTreeSet::new(), "{same}");
    let clang = run(
        &[("DX_TEST_CC", "clang"), ("DX_TEST_LATE", "a")],
        Ending::Unsaved,
    );
    assert!(changed_repos(&clang).contains("@@+cc+repo"), "{clang}");
    let late = run(
        &[("DX_TEST_CC", "gcc"), ("DX_TEST_LATE", "b")],
        Ending::Unsaved,
    );
    assert_eq!(
        changed_repos(&late),
        BTreeSet::from(["@@+late+repo".to_owned()]),
        "{late}"
    );
}

struct Reported<'runner> {
    inner: &'runner dyn QueryRunner,
    env: &'runner [(&'runner str, &'runner str)],
}

impl QueryRunner for Reported<'_> {
    fn bazel_runs(&self) -> usize {
        self.inner.bazel_runs()
    }

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_query(argv, cwd)
    }

    fn effective_options(&self, _argv: &[String], _cwd: &Path) -> Option<dx_bep::ParsedOptions> {
        Some(dx_bep::ParsedOptions {
            client_env: self
                .env
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            ..dx_bep::ParsedOptions::default()
        })
    }
}

#[test]
fn an_env_var_a_bazel_wrapper_exports_selects_the_repos_that_read_it_once_it_changes() {
    let output_base = dx_test_scratch::tempdir("dx-cli-fetched-env-wrapper-");
    write(
        output_base.path(),
        "external/@+cc+repo.marker",
        "abc\nENV:DX_TEST_WRAPPED_CC gcc\n",
    )
    .unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    let dir = repo();
    let root = dir.path();
    write(
        root,
        "tools/bazel",
        "#!/bin/sh\nexec \"$BAZEL_REAL\" \"$@\"\n",
    )
    .unwrap();
    let repos = format!(
        "{BAZEL_TOOLS}\n{}",
        r#"{"canonicalName":"+cc+repo","repoRuleName":"cc_autoconf","attribute":[]}"#
    );
    let graph = rules_graph(&[
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:cc", "ruleInput": ["@@+cc+repo//:cc"]}),
    ]);
    let run = |cc: &str| {
        let git = GitRunner::with_repos(&[&graph, &graph, &graph], &repos, &repos);
        let housed = Housed {
            inner: &git,
            output_base: Some(output_base.path()),
        };
        let env = [("DX_TEST_WRAPPED_CC", cc)];
        let runner = Reported {
            inner: &housed,
            env: &env,
        };
        let cached = PersistentGraphQuery::new(&runner);
        let (plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        save_baseline(
            0,
            after_build(pending, &invocation, root, &cached),
            &RunRecord::default(),
            &mut Vec::new(),
        );
        plan.json(Command::Test)
    };
    let _whole = run("gcc");
    let same = run("gcc");
    assert_eq!(same["targets"], json!([]), "{same}");
    let changed = run("clang");
    let widened = changed["widened"].as_array().expect("widened");
    assert!(
        widened.contains(&json!({
            "reason": "changed external repos",
            "repos": ["@@+cc+repo"],
            "scope": "rdeps(//..., @@+cc+repo)",
        })),
        "{changed}"
    );
}

#[test]
fn a_red_run_without_a_baseline_saves_its_baseline_and_rule_graph_for_the_next_run() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    let runner = GitRunner::new(&[&graph(), &graph()]);
    let resolve = || {
        let cached = PersistentGraphQuery::new(&runner);
        let (plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        save_baseline(1, pending, &RunRecord::default(), &mut Vec::new());
        plan.json(Command::Test)
    };
    let first = resolve();
    write(root, "a/new.txt", "new\n").unwrap();
    let second = resolve();
    assert_eq!(first["base"], json!("none"));
    assert_ne!(second["base"], json!("none"));
    assert_eq!(
        *runner.expressions.borrow(),
        [
            "let graph = deps(//...) in kind('rule', $graph) + buildfiles($graph)",
            "let graph = deps(siblings(\"//a:BUILD.bazel\")) in kind('rule', $graph) + buildfiles($graph)"
        ]
    );
    assert_eq!(second["targets"], first["targets"]);
}

#[test]
fn check_json_reports_the_selected_tests() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = graph();
    let (plan, _) = run(dir.path(), Command::Check, &[&graph]);
    assert_eq!(plan.json(Command::Check)["tests"], json!(["//a:t"]));
}

#[test]
fn resolving_line_uses_the_summary_base() {
    let base = "0123456789abcdef0123456789abcdef01234567";
    let line = resolving_line(base);
    assert_eq!(
        line,
        "dx: affected: resolving changes since baseline 0123456789ab"
    );
    let plan = AffectedPlan {
        base: base.to_owned(),
        changed_files: Vec::new(),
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
        widened: Vec::new(),
    };
    assert!(
        plan.summary()
            .ends_with(&format!("since baseline {}", short_base(base)))
    );
    assert!(line.ends_with(&short_base(base)));
}

#[test]
fn manual_rules_the_graph_reaches_are_left_out() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = graph();
    let (plan, _) = run(dir.path(), Command::Build, &[&graph]);
    assert!(
        !plan.targets.contains(&"//a:m".to_owned()),
        "{:?}",
        plan.targets
    );
}

#[test]
fn security_with_no_owned_targets_still_runs_the_secrets_scan() {
    let dir = repo();
    write(dir.path(), "a/key.txt", "secret\n").unwrap();
    let graph = graph();
    let (plan, _) = run(dir.path(), Command::Security, &[&graph]);
    assert!(plan.targets.is_empty(), "{:?}", plan.targets);
    assert!(!plan.empty());
}

#[test]
fn security_with_no_changes_is_empty() {
    let dir = repo();
    let (plan, _) = run(dir.path(), Command::Security, &[]);
    assert!(plan.changed_files.is_empty(), "{:?}", plan.changed_files);
    assert!(!plan.unscoped);
    assert!(plan.empty());
}

#[test]
fn json_reports_base_files_targets_and_widening() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = graph();
    let (plan, _) = run(dir.path(), Command::Build, &[&graph]);
    let value = plan.json(Command::Build);
    assert!(value.get("tests").is_none());
    assert_eq!(value["changed_files"], json!(["a/a.txt"]));
    assert_eq!(value["targets"], json!(["//a:lib", "//a:t"]));
    assert_eq!(value["widened"], json!([]));
    assert_eq!(value["base"], json!("main"));
}

#[test]
fn json_reports_the_external_repos_a_cargo_lock_update_changes() {
    let (dir, lock) = bumped_cargo_lock();
    let root = dir.path();
    let graph = rules_graph(&[
        json!({"name": "//a:serde_user", "ruleInput": ["@@rules_rs++crate+crates//serde:serde"]}),
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
    ]);
    let (plan, runner) = run_on(
        root,
        Command::Build,
        Scoping {
            lint: LintScope::DirectUsers,
            named: &[],
        },
        &[],
        GitRunner::with_repos(&[&graph], &crates_hub("1.0.1"), &crates_hub("1.0.2")),
    );
    assert_eq!(plan.changed_files, [lock]);
    assert_eq!(plan.targets, ["//a:serde_user"]);
    assert_eq!(
        plan.json(Command::Build)["widened"],
        json!([{
            "scope": "rdeps(//..., @@rules_rs++crate+crates)",
            "reason": "changed external repos",
            "repos": ["@@rules_rs++crate+crates"],
        }])
    );
    assert_eq!(*runner.expressions.borrow(), ["kind('rule', deps(//...))"]);
}

#[test]
fn a_lock_update_that_changes_no_external_repo_runs_everything() {
    let (dir, lock) = bumped_cargo_lock();
    let (plan, _) = run(dir.path(), Command::Build, &[&graph()]);
    assert!(plan.whole_repo);
    assert_eq!(
        plan.widened[0].reason,
        format!("{lock} changed, but no external repo did")
    );
}

#[test]
fn check_lints_dependents_when_a_lock_update_changes_external_crates() {
    let (dir, _) = bumped_cargo_lock();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let graph = rules_graph(&[
        json!({"name": "//a:serde_user", "ruleInput": ["@@rules_rs++crate+crates//serde:serde"]}),
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
    ]);
    let (plan, _) = run_on(
        root,
        Command::Check,
        Scoping {
            lint: LintScope::DirectUsers,
            named: &[],
        },
        &[],
        GitRunner::with_repos(&[&graph], &crates_hub("1.0.1"), &crates_hub("1.0.2")),
    );
    assert_eq!(plan.targets, ["//a:lib", "//a:serde_user"]);
    assert_eq!(plan.format, ["//a:lib"]);
    assert_eq!(plan.lint, ["//a:lib", "//a:serde_user"]);
}

#[test]
fn scopes_narrow_the_affected_plan() {
    let labels =
        |items: &[&str]| -> Vec<String> { items.iter().map(|item| (*item).to_owned()).collect() };
    let mut plan = AffectedPlan {
        base: "b".to_owned(),
        changed_files: labels(&["svc/a.rs", "web/b.ts"]),
        coverage_tests: None,
        format: labels(&["//svc/api:lib", "//web:app"]),
        generate: labels(&["//svc/api:all", "//web:all", "//..."]),
        graph: None,
        lint: labels(&["//svc/api:lib", "//svc/api:test", "//web:app"]),
        targets: labels(&["//svc/api:lib", "//svc:bin", "//web:app"]),
        tests: labels(&["//svc/api:test", "//web:test"]),
        typecheck: labels(&["//svc/api:lib", "//svc:bin", "//web:app"]),
        queried_bazel: false,
        unscoped: false,
        skipped_packages: Vec::new(),
        whole_repo: false,
        why: Vec::new(),
        widened: Vec::new(),
    };
    narrow_to_scope(&mut plan, &labels(&["//svc/api/...", "//svc:bin"]));
    assert_eq!(plan.targets, labels(&["//svc/api:lib", "//svc:bin"]));
    assert_eq!(plan.tests, labels(&["//svc/api:test"]));
    assert_eq!(plan.format, labels(&["//svc/api:lib"]));
    assert_eq!(plan.lint, labels(&["//svc/api:lib", "//svc/api:test"]));
    assert_eq!(plan.typecheck, labels(&["//svc/api:lib", "//svc:bin"]));
    assert_eq!(plan.generate, labels(&["//svc:all", "//svc/api/..."]));
    narrow_to_scope(&mut plan, &labels(&["//svc:bin"]));
    assert_eq!(plan.targets, labels(&["//svc:bin"]));
    assert!(plan.format.is_empty(), "{:?}", plan.format);
    assert!(plan.lint.is_empty(), "{:?}", plan.lint);
    assert!(!plan.empty());
    narrow_to_scope(&mut plan, &labels(&["//web/..."]));
    assert!(plan.empty());
}

#[test]
fn exit_after_finish_keeps_the_code_or_reports_the_stdout_failure() {
    assert_eq!(exit_after_finish(0, Ok(())), 0i32);
    let broken = || Err(Error::from(ErrorKind::BrokenPipe));
    assert_eq!(exit_after_finish(0, broken()), dx_process::EXIT_BROKEN_PIPE);
    assert_eq!(exit_after_finish(3, broken()), 3i32);
}

#[test]
fn injector_adds_affected_to_the_first_line_only() {
    let mut sink: Vec<u8> = Vec::new();
    {
        let mut injector = InjectAffected::new(&mut sink, json!({"base": "b"}));
        injector
            .write_all(b"{\"event\":\"command_started\"}\n{\"event\":\"x\"}\n")
            .expect("write");
        injector.finish().expect("finish");
    }
    let text = String::from_utf8(sink).expect("utf8");
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].contains("\"affected\":{\"base\":\"b\"}"));
    assert_eq!(lines[1], "{\"event\":\"x\"}");
}

#[test]
fn plan_only_emits_the_started_event_of_a_whole_repo_plan() {
    let dir = repo();
    write(dir.path(), ".bazelversion", "9.0.0\n").unwrap();
    let graph = graph();
    for command in ["build", "test", "check"] {
        let _runs =
            plan_only_matches_the_started_event_of_the_build(dir.path(), command, &[&graph]);
    }
}

#[test]
fn plan_only_emits_the_started_event_of_a_widened_plan() {
    let dir = repo();
    let root = dir.path();
    write(root, "defs.bzl", "x = 1\n").unwrap();
    write(root, "a/BUILD.bazel", "load(\"//:defs.bzl\", \"x\")\n").unwrap();
    dx_test_git::commit_all(root, root, "defs");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["branch", "--force", "main"],
    ));
    write(root, "defs.bzl", "x = 2\n").unwrap();
    let graph = graph();
    let _runs = plan_only_matches_the_started_event_of_the_build(root, "build", &[&graph]);
    let (_, planned, _) = drive(
        root,
        &["build", "--affected", "--output=json", "--plan-only"],
        &[&graph],
    );
    assert_eq!(
        planned[0]["affected"]["widened"],
        json!([{"scope": "//a:all", "reason": "loads defs.bzl"}])
    );
}

#[test]
fn plan_only_emits_the_started_event_of_a_narrow_plan() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = graph();
    let _runs = plan_only_matches_the_started_event_of_the_build(dir.path(), "build", &[&graph]);
}

#[test]
fn plan_only_emits_the_started_event_of_an_empty_plan() {
    let dir = repo();
    for command in ["build", "test", "check"] {
        let _runs = plan_only_matches_the_started_event_of_the_build(dir.path(), command, &[]);
    }
}

#[test]
fn plan_only_text_of_an_empty_plan_leaves_stdout_empty() {
    let dir = repo();
    let (code, out, err) = empty_exit(dir.path(), &["build", "--affected", "--plan-only"]);
    assert_eq!(code, 0i32);
    assert_eq!(out, "");
    assert_eq!(err, "no affected targets\n");
}

#[test]
fn plan_only_text_lists_the_targets_without_building() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let invocation =
        args::parse(&cli::strings(&["build", "--affected", "--plan-only"])).expect("parses");
    let (plan, _) = run(dir.path(), Command::Build, &[&graph()]);
    let mut out = Vec::new();
    assert_eq!(list_plan(&invocation, &plan, &mut out), 0i32);
    assert_eq!(
        String::from_utf8(out).expect("utf8"),
        format!("{}\n", plan.targets.join("\n"))
    );
}

#[test]
fn workspace_below_the_git_root_maps_changes_without_widening() {
    let (dir, workspace) = nested_repo("module(name = \"x\")\n");
    write(dir.path(), "sub/a/a.txt", "changed\n").unwrap();
    let graph = graph();
    let (plan, _) = run(&workspace, Command::Build, &[&graph]);
    assert_eq!(plan.changed_files, ["a/a.txt"]);
    assert!(plan.widened.is_empty(), "{:?}", plan.widened);
}

#[test]
fn changes_outside_a_nested_workspace_select_nothing() {
    let (dir, workspace) = nested_repo("module(name = \"x\")\n");
    write(dir.path(), "frontend/x.ts", "changed\n").unwrap();
    write(dir.path(), "frontend/new.ts", "new\n").unwrap();
    let (plan, runner) = run(&workspace, Command::Test, &[]);
    assert!(plan.empty());
    assert!(runner.expressions.borrow().is_empty());
}

#[test]
fn a_query_that_cannot_start_exits_1_and_a_git_problem_exits_2() {
    let launch = PlanError::Resolve(dx_plan::resolve::ResolveError::QueryFailed {
        label: "graph".to_owned(),
        failure: dx_plan::resolve::QueryFailure::Launch {
            detail: "not found".to_owned(),
        },
    });
    let git = PlanError::Git("not inside a git work tree".to_owned());
    for (failure, want_code, want_exit) in [
        (launch, "query_launch_failed", 1i32),
        (git, "invalid_arguments", 2i32),
    ] {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let exit = report(&failure, OutputMode::Json, &mut out, &mut err);
        let text = String::from_utf8(out).expect("utf8");
        assert_eq!(exit, want_exit, "{text}");
        assert!(
            text.contains(&format!("\"code\":\"{want_code}\"")),
            "{text}"
        );
    }
}

#[test]
fn local_path_override_change_outside_the_workspace_widens() {
    let (dir, workspace) = nested_repo(OVERRIDE);
    write(dir.path(), "lib/l.txt", "changed\n").unwrap();
    let (plan, _) = run(&workspace, Command::Test, &[&graph()]);
    assert_eq!(plan.targets, ["//a:t"]);
    assert_eq!(plan.widened[0].reason, "local_path_override ../lib");
}

struct WrappedBazel {
    adds: RefCell<Vec<String>>,
    inner: dx_cli_testing::FakeRunner,
    startup: RefCell<Vec<String>>,
}

impl Runner for WrappedBazel {
    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        let status = self.inner.run(argv, cwd, env)?;
        if let Some(bep) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            let mut bytes = bazel_bep(argv, &self.startup.borrow(), &self.adds.borrow());
            bytes.extend(fs::read(bep).unwrap_or_default());
            fs::write(bep, bytes)?;
        }
        Ok(status)
    }
}

fn wrapped_run(root: &Path, query: &GitRunner, adds: &[&str]) -> (i32, String, Vec<Value>) {
    wrapped_run_with(root, query, adds, &[])
}

fn wrapped_run_with(
    root: &Path,
    query: &GitRunner,
    adds: &[&str],
    bazel: &[&str],
) -> (i32, String, Vec<Value>) {
    let mut words = vec!["build", "--affected", "--output=json"];
    if !bazel.is_empty() {
        words.push("--");
        words.extend(bazel);
    }
    let (code, err, out) = wrapped_command(root, query, adds, &words);
    let events = out
        .lines()
        .map(|line| serde_json::from_str(line).expect("json event"))
        .collect();
    (code, err, events)
}

fn wrapped_command(
    root: &Path,
    query: &GitRunner,
    adds: &[&str],
    words: &[&str],
) -> (i32, String, String) {
    let invocation = args::parse(&cli::strings(words)).expect("parses");
    let harness = Harness {
        intended: Some(dx_cli_testing::intended_witness("check", true, "", "")),
        ..Harness::new("wrapped")
    };
    let runner = WrappedBazel {
        adds: RefCell::new(cli::strings(adds)),
        inner: harness.runner(),
        startup: query.wrapper_startup.clone(),
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = execute_affected(
        &invocation,
        Env {
            workspace: root,
            runner: &runner,
            query_runner: query,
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
    (
        code,
        String::from_utf8(err).expect("utf8"),
        String::from_utf8(out).expect("utf8"),
    )
}

#[test]
fn a_wrapper_that_passes_options_its_probe_did_not_report_fails_a_narrow_run_once() {
    let dir = repo();
    let root = dir.path();
    let graphs = vec![graph(); 8];
    let answers: Vec<&str> = graphs.iter().map(String::as_str).collect();
    let query = GitRunner::new(&answers);
    let unread = "the Bazel wrapper passed options the plan did not probe";
    let step = |adds: &[&str]| {
        let (code, err, events) = wrapped_run(root, &query, adds);
        let finished = events
            .iter()
            .filter(|event| event["event"] == json!("command_finished"))
            .count();
        assert_eq!(finished, 1, "one JSON stream: {err}");
        (
            code,
            events[0]["affected"]["whole_repo"].clone(),
            err.contains(unread),
        )
    };
    assert_eq!(step(&[]), (0, json!(true), false));
    assert!(query.probes.borrow().is_empty(), "no wrapper, no probe");
    write(root, "tools/bazel", "#!/bin/sh\n").unwrap();
    *query.wrapper_adds.borrow_mut() = cli::strings(&["--config=ci"]);
    assert_eq!(step(&["--config=ci"]), (0, json!(true), false));
    assert_eq!(*query.probes.borrow(), ["build"]);
    write(root, "a/a.txt", "changed\n").unwrap();
    assert_eq!(step(&["--config=ci"]), (0, json!(false), false));
    write(root, "a/b.txt", "changed\n").unwrap();
    assert_eq!(
        step(&["--config=ci", "--define=x=1"]),
        (1, json!(false), true)
    );
    assert_eq!(step(&["--config=ci"]), (0, json!(true), false));
}

#[test]
fn a_startup_option_a_wrapper_reads_from_an_outside_file_keys_the_baseline() {
    let dir = repo();
    let root = dir.path();
    let graphs = vec![graph(); 8];
    let answers: Vec<&str> = graphs.iter().map(String::as_str).collect();
    let query = GitRunner::new(&answers);
    let step = |whole: bool| {
        let (code, err, events) = wrapped_run(root, &query, &[]);
        assert_eq!(
            (code, &events[0]["affected"]["whole_repo"]),
            (0, &json!(whole)),
            "{err}"
        );
    };
    write(root, "tools/bazel", "#!/bin/sh\n").unwrap();
    *query.wrapper_startup.borrow_mut() = cli::strings(&["--host_jvm_args=-Dfile=1"]);
    step(true);
    write(root, "a/a.txt", "changed\n").unwrap();
    step(false);
    *query.wrapper_startup.borrow_mut() = cli::strings(&["--host_jvm_args=-Dfile=2"]);
    write(root, "a/b.txt", "changed\n").unwrap();
    step(true);
}

#[test]
fn a_wrapper_that_drops_an_option_dx_passed_fails_a_narrow_run_once() {
    let dir = repo();
    let root = dir.path();
    let graphs = vec![graph(); 8];
    let answers: Vec<&str> = graphs.iter().map(String::as_str).collect();
    let query = GitRunner::new(&answers);
    let unread = "the Bazel wrapper passed options the plan did not probe";
    let feature = ["--//:feature=on"];
    let step = |adds: &[&str], expected: i32, whole: bool| {
        let (code, err, events) = wrapped_run_with(root, &query, adds, &feature);
        assert_eq!(
            (code, &events[0]["affected"]["whole_repo"]),
            (expected, &json!(whole)),
            "{err}"
        );
        err.contains(unread)
    };
    write(root, "tools/bazel", "#!/bin/sh\n").unwrap();
    assert!(!step(&[], 0, true));
    for dropped in ["--drop=--config=dx_build_dev", "--drop=--//:feature=on"] {
        write(root, "a/a.txt", dropped).unwrap();
        assert!(step(&[dropped], 1, false), "{dropped}");
        assert!(!step(&[], 0, true), "{dropped}");
    }
}

#[test]
fn a_wrapped_run_is_checked_against_its_whole_command_line() {
    let dir = repo();
    let root = dir.path();
    let graphs = vec![graph(); 16];
    let answers: Vec<&str> = graphs.iter().map(String::as_str).collect();
    let query = GitRunner::new(&answers);
    let unread = "the Bazel wrapper passed options the plan did not probe";
    let step = |adds: &[&str], expected: i32, whole: bool| {
        let (code, err, out) = wrapped_command(
            root,
            &query,
            adds,
            &["generate", "--affected", "--output=json"],
        );
        let events: Vec<Value> = out
            .lines()
            .map(|line| serde_json::from_str(line).expect("json event"))
            .collect();
        assert_eq!(
            (code, &events[0]["affected"]["whole_repo"]),
            (expected, &json!(whole)),
            "{adds:?} {err}"
        );
        err.contains(unread)
    };
    write(root, "tools/bazel", "#!/bin/sh\n").unwrap();
    assert!(!step(&[], 0, true));
    write(root, "a/a.txt", "changed\n").unwrap();
    assert!(
        !step(&[], 0, false),
        "the Starlark flags dx passes to a run are not the wrapper's"
    );
    for changed in [
        "--feat=on",
        "--feat=off",
        "--//:feature=off",
        "--drop=--@rules_dx//config:clippy_output_diagnostics=true",
    ] {
        write(root, "a/a.txt", changed).unwrap();
        assert!(step(&[changed], 1, false), "{changed}");
        assert!(!step(&[], 0, true), "{changed}");
    }
    *query.wrapper_adds.borrow_mut() = cli::strings(&["--feat=off"]);
    assert!(!step(&["--feat=off"], 0, true));
    write(root, "a/b.txt", "changed\n").unwrap();
    assert!(
        !step(&["--feat=off"], 0, false),
        "an alias the wrapper always passes is probed"
    );
}

#[test]
fn the_sync_after_a_narrow_wrapped_test_run_is_not_a_mismatch() {
    let dir = repo();
    let root = dir.path();
    let graphs = vec![graph(); 8];
    let answers: Vec<&str> = graphs.iter().map(String::as_str).collect();
    let query = GitRunner::new(&answers);
    write(root, "tools/bazel", "#!/bin/sh\n").unwrap();
    fs::create_dir_all(
        dx_path::state::local_dir(root)
            .join(dx_path::state::SETUPS)
            .join(dx_path::state::CURRENT),
    )
    .unwrap();
    let fresh = Harness::new("wrapped-sync");
    let uri = dx_cli_testing::write_bep_artifact(
        &fresh,
        "test.xml",
        br#"<testsuites><testsuite name="s"><testcase name="passes" classname="c"/></testsuite></testsuites>"#,
    );
    let harness = Harness {
        raw_bep: Some(vec![dx_cli_testing::test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..fresh
    };
    let runner = WrappedBazel {
        adds: RefCell::new(Vec::new()),
        inner: harness.runner(),
        startup: query.wrapper_startup.clone(),
    };
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    let step = || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = execute(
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
        (code, String::from_utf8(err).expect("utf8"))
    };
    let (whole, whole_err) = step();
    assert_eq!(whole, 0i32, "{whole_err}");
    assert!(!whole_err.contains("did not probe"), "{whole_err}");
    let artifact = harness.temp.join("gen.rs");
    fs::write(&artifact, "pub fn a() {}\n").unwrap();
    let record = crate::exec::sync_fingerprint::Record {
        artifacts: vec![artifact.clone()],
        sources: Vec::new(),
        targets: Vec::new(),
    };
    crate::exec::sync_fingerprint::record(root, &record, None).unwrap();
    fs::write(&artifact, "pub fn b() {}\n").unwrap();
    write(root, "a/a.txt", "changed\n").unwrap();
    harness.build_argv.borrow_mut().clear();
    let (code, err) = step();
    assert_eq!(code, 0i32, "{err}");
    assert!(err.contains("1 targets from 1 changed files"), "{err}");
    let launched = harness.build_argv.borrow().clone();
    assert!(
        launched.iter().any(|argv| argv
            .iter()
            .any(|arg| arg.contains(dx_codegen::OUTPUT_GROUP))),
        "{launched:?}"
    );
}

#[test]
fn every_bazel_verb_an_affected_command_runs_is_probed() {
    let verbs = |words: &[&str]| probed_verbs(&args::parse(&cli::strings(words)).expect("parses"));
    assert_eq!(verbs(&["build", "--affected"]), ["build"]);
    assert_eq!(verbs(&["test", "--affected"]), ["test"]);
    assert_eq!(verbs(&["coverage", "--affected"]), ["coverage"]);
    assert_eq!(verbs(&["generate", "--affected"]), ["run"]);
    assert_eq!(verbs(&["deploy", "--affected"]), ["build", "run"]);
    assert_eq!(verbs(&["check", "--affected"]), ["run", "build", "test"]);
    assert_eq!(
        verbs(&["check", "--affected", "--coverage"]),
        ["run", "build", "test", "coverage"]
    );
}
