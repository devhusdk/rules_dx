use super::*;
use crate::exec::test_support::{test_result_line, write_bep_artifact};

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

fn wrapped_repo() -> dx_test_scratch::TempDir {
    let dir = repo();
    let root = dir.path();
    write(root, "tools/bazel", "exec bazel \"$@\"\n").unwrap();
    write(root, ".bazelrc", "build -c opt\n").unwrap();
    write(root, "test.rc", "test --test_output=errors\n").unwrap();
    let first = test_loading(root, &[".bazelrc"]);
    assert_eq!(
        (first.code, first.runs),
        (0i32, 1),
        "the first run covers everything: {}",
        first.err
    );
    dir
}

struct Wrapped {
    code: i32,
    err: String,
    out: String,
    probes: Vec<String>,
    runs: usize,
}

const RERUN: &str = "Bazel loaded rc files the plan did not cover";

fn test_loading(root: &Path, loaded: &[&str]) -> Wrapped {
    run_wrapped(root, &["test", "--affected"], Some(loaded), loaded)
}

fn run_wrapped(root: &Path, words: &[&str], probed: Option<&[&str]>, loaded: &[&str]) -> Wrapped {
    let invocation = args::parse(&cli::strings(words)).expect("parses");
    let graph = graph();
    let mut query = GitRunner::new(&[&graph, "", "", "", "", "", "", "", ""]);
    query.probed = probed.map(|rels| rels.iter().map(|rel| root.join(rel)).collect());
    let mut harness = Harness::new("wrapped-rc");
    let uri = write_bep_artifact(
        &harness,
        "test.xml",
        br#"<testsuites><testsuite name="s"><testcase name="passes" classname="c"/></testsuite></testsuites>"#,
    );
    let mut line = vec!["--rc_source=client".to_owned()];
    line.extend(
        loaded
            .iter()
            .map(|rel| format!("--rc_source={}", root.join(rel).display())),
    );
    harness.raw_bep = Some(vec![
        json!({"id": {"unstructuredCommandLine": {}}, "unstructuredCommandLine": {"args": line}})
            .to_string(),
        test_result_line("//a:t", &[("test.xml".to_owned(), uri)]),
    ]);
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
    let runs = runner.build_argv.borrow().len();
    Wrapped {
        code,
        err: String::from_utf8(err).expect("utf8"),
        out: String::from_utf8(out).expect("utf8"),
        probes: query.probes.take(),
        runs,
    }
}

#[test]
fn a_test_only_rc_file_the_probe_reports_widens_the_plan_until_a_run_records_it() {
    let dir = wrapped_repo();
    let root = dir.path();
    let loaded = [".bazelrc", "test.rc"];
    write(root, "a/a.txt", "changed\n").unwrap();
    let first = test_loading(root, &loaded);
    assert_eq!((first.code, first.runs), (0i32, 1), "{}", first.err);
    assert_eq!(first.probes, ["test"]);
    assert!(
        first.err.contains("the rc files it loads changed"),
        "{}",
        first.err
    );
    assert!(!first.err.contains(RERUN), "{}", first.err);
    write(root, "a/b.txt", "changed\n").unwrap();
    let covered = test_loading(root, &loaded);
    assert_eq!((covered.code, covered.runs), (0i32, 1), "{}", covered.err);
    assert!(!covered.err.contains("widened"), "{}", covered.err);
    write(root, "test.rc", "test --test_output=all\n").unwrap();
    let edited = test_loading(root, &loaded);
    assert_eq!((edited.code, edited.runs), (0i32, 1), "{}", edited.err);
    assert!(
        edited.err.contains("the rc files it loads changed"),
        "{}",
        edited.err
    );
}

#[test]
fn an_empty_plan_still_runs_everything_when_the_probe_reports_a_new_rc_file() {
    let dir = wrapped_repo();
    let root = dir.path();
    let widened = test_loading(root, &[".bazelrc", "test.rc"]);
    assert_eq!((widened.code, widened.runs), (0i32, 1), "{}", widened.err);
    assert!(
        widened.err.contains("the rc files it loads changed"),
        "{}",
        widened.err
    );
    let unchanged = test_loading(root, &[".bazelrc", "test.rc"]);
    assert_eq!(
        (unchanged.code, unchanged.runs),
        (0i32, 0),
        "{}",
        unchanged.err
    );
    assert!(
        unchanged.out.contains("no affected targets"),
        "{}",
        unchanged.out
    );
}

#[test]
fn a_plan_only_listing_covers_the_rc_files_the_probe_reports() {
    let dir = wrapped_repo();
    let root = dir.path();
    let loaded = [".bazelrc", "test.rc"];
    let words = ["test", "--affected", "--plan-only"];
    let listed = run_wrapped(root, &words, Some(&loaded), &loaded);
    assert_eq!((listed.code, listed.runs), (0i32, 0), "{}", listed.err);
    assert!(listed.out.contains("//a:t"), "{}", listed.out);
    let again = run_wrapped(root, &words, Some(&loaded), &loaded);
    assert!(
        again.out.contains("//a:t"),
        "plan-only saves nothing: {}",
        again.out
    );
    let unchanged = run_wrapped(root, &words, Some(&[".bazelrc"]), &[".bazelrc"]);
    assert!(
        unchanged.out.contains("//a:t"),
        "the record keeps test.rc: {}",
        unchanged.out
    );
}

#[test]
fn a_wrapper_that_bazel_does_not_report_on_runs_everything() {
    let dir = wrapped_repo();
    let root = dir.path();
    let unreported = run_wrapped(root, &["test", "--affected"], None, &[".bazelrc"]);
    assert_eq!(
        (unreported.code, unreported.runs),
        (0i32, 1),
        "{}",
        unreported.err
    );
    assert!(
        unreported.err.contains("rc files are not recorded yet"),
        "{}",
        unreported.err
    );
}

#[test]
fn check_probes_every_verb_it_runs() {
    let dir = wrapped_repo();
    let root = dir.path();
    for (words, verbs) in [
        (
            &["check", "--affected", "--plan-only"][..],
            &["build", "test"][..],
        ),
        (
            &["check", "--affected", "--plan-only", "--coverage"][..],
            &["build", "test", "coverage"][..],
        ),
        (&["build", "--affected", "--plan-only"][..], &["build"][..]),
    ] {
        let probed = run_wrapped(root, words, Some(&[".bazelrc"]), &[".bazelrc"]);
        assert_eq!(probed.probes, verbs, "{words:?}: {}", probed.err);
    }
}

#[test]
fn a_run_that_loads_an_rc_file_the_probe_missed_reruns_the_whole_scope_once() {
    let dir = wrapped_repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let rerun = run_wrapped(
        root,
        &["test", "--affected"],
        Some(&[".bazelrc"]),
        &[".bazelrc", "test.rc"],
    );
    assert_eq!((rerun.code, rerun.runs), (0i32, 2), "{}", rerun.err);
    assert!(rerun.err.contains(RERUN), "{}", rerun.err);
    write(root, "a/b.txt", "changed\n").unwrap();
    let covered = test_loading(root, &[".bazelrc", "test.rc"]);
    assert_eq!((covered.code, covered.runs), (0i32, 1), "{}", covered.err);
}

#[test]
fn a_json_rerun_prints_one_event_stream() {
    let dir = wrapped_repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let rerun = run_wrapped(
        root,
        &["test", "--affected", "--output=json"],
        Some(&[".bazelrc"]),
        &[".bazelrc", "test.rc"],
    );
    assert_eq!((rerun.code, rerun.runs), (0i32, 2), "{}", rerun.err);
    let events: Vec<Value> = rerun
        .out
        .lines()
        .map(|line| serde_json::from_str(line).expect("json line"))
        .collect();
    let named = |name: &str| events.iter().filter(|event| event["event"] == name).count();
    assert_eq!(
        (named("command_started"), named("command_finished")),
        (1, 1),
        "{}",
        rerun.out
    );
    assert!(events[0]["affected"].is_object(), "{}", rerun.out);
    assert_eq!(events.last().expect("events")["event"], "command_finished");
}

#[test]
fn a_run_that_loads_only_recorded_rc_files_runs_once() {
    let dir = wrapped_repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let narrow = test_loading(root, &[".bazelrc"]);
    assert_eq!((narrow.code, narrow.runs), (0i32, 1), "{}", narrow.err);
    assert!(!narrow.err.contains(RERUN), "{}", narrow.err);
}
