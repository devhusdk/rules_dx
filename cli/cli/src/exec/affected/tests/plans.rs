use super::*;

#[test]
fn widened_deploy_selects_every_release_deployment() {
    let dir = repo();
    write(dir.path(), ".bazelversion", "9.0.0\n").unwrap();
    let graph = deploy_graph(&["release"]);
    let (plan, runner) = run(dir.path(), Command::Deploy, &[&graph]);
    assert_eq!(plan.targets, ["//a:ship"]);
    assert_eq!(plan.widened[0].scope, "//...");
    assert_eq!(*runner.expressions.borrow(), ["kind('rule', deps(//...))"]);
}

#[test]
fn widened_deploy_without_release_deployments_selects_nothing() {
    let dir = repo();
    write(dir.path(), ".bazelversion", "9.0.0\n").unwrap();
    let graph = deploy_graph(&["release-notes"]);
    let (plan, _) = run(dir.path(), Command::Deploy, &[&graph]);
    assert!(plan.targets.is_empty(), "{:?}", plan.targets);
    assert_eq!(plan.widened[0].scope, "//...");
}

#[test]
fn bzl_change_selects_loading_package_and_rdeps() {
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
    let (plan, runner) = run(root, Command::Build, &[&graph]);
    assert_eq!(plan.changed_files, ["defs.bzl"]);
    assert_eq!(
        plan.targets,
        ["//a:android", "//a:lib", "//a:ruby", "//a:t"]
    );
    assert_eq!(plan.widened.len(), 1);
    assert_eq!(plan.widened[0].scope, "//a:all");
    let summary = plan.summary();
    assert!(
        summary.contains("widened to //a:all (loads defs.bzl)"),
        "{summary}"
    );
    assert!(!summary.contains("//..."), "{summary}");
    assert_eq!(
        plan.json(Command::Build)["widened"],
        json!([{"scope": "//a:all", "reason": "loads defs.bzl"}])
    );
    let expressions = runner.expressions.borrow();
    assert_eq!(expressions.len(), 1);
    assert!(
        expressions
            .iter()
            .all(|expression| !expression.contains("rbuildfiles")),
        "{expressions:?}"
    );
}

#[test]
fn scl_change_selects_loading_package_and_rdeps() {
    let dir = repo();
    let root = dir.path();
    write(root, "defs.scl", "x = 1\n").unwrap();
    write(root, "a/BUILD.bazel", "load(\"//:defs.scl\", \"x\")\n").unwrap();
    dx_test_git::commit_all(root, root, "defs");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["branch", "--force", "main"],
    ));
    write(root, "defs.scl", "x = 2\n").unwrap();
    let graph = graph();
    let (plan, runner) = run(root, Command::Build, &[&graph]);
    assert_eq!(plan.changed_files, ["defs.scl"]);
    assert_eq!(
        plan.targets,
        ["//a:android", "//a:lib", "//a:ruby", "//a:t"]
    );
    assert_eq!(plan.widened.len(), 1);
    assert_eq!(plan.widened[0].scope, "//a:all");
    let summary = plan.summary();
    assert!(
        summary.contains("widened to //a:all (loads defs.scl)"),
        "{summary}"
    );
    assert!(!summary.contains("//..."), "{summary}");
    assert_eq!(
        plan.json(Command::Build)["widened"],
        json!([{"scope": "//a:all", "reason": "loads defs.scl"}])
    );
    let expressions = runner.expressions.borrow();
    assert_eq!(expressions.len(), 1);
    assert!(
        expressions
            .iter()
            .all(|expression| !expression.contains("rbuildfiles")),
        "{expressions:?}"
    );
}

#[test]
fn build_file_edit_selects_its_package_and_rdeps() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/BUILD.bazel", "filegroup(name = \"extra\")\n").unwrap();
    let graph = graph();
    let (plan, _) = run(root, Command::Build, &[&graph]);
    assert_eq!(plan.changed_files, ["a/BUILD.bazel"]);
    assert_eq!(
        plan.targets,
        ["//a:android", "//a:lib", "//a:ruby", "//a:t"]
    );
    assert_eq!(
        plan.json(Command::Build)["widened"],
        json!([{"scope": "//a:all", "reason": "build file a/BUILD.bazel"}])
    );
    let summary = plan.summary();
    assert!(
        summary.contains("widened to //a:all (build file a/BUILD.bazel)"),
        "{summary}"
    );
    assert!(!summary.contains("//..."), "{summary}");
    let (plan_17, _) = run(root, Command::Test, &[&graph]);
    assert_eq!(plan_17.targets, ["//a:t"]);
}

#[test]
fn a_consumer_fixture_edit_selects_the_tests_that_read_its_snapshot() {
    let dir = fixture_repo();
    let root = dir.path();
    write(root, "lua/tests/consumer/hello.lua", "print(2)\n").unwrap();
    let graph = fixture_graph(true);
    let (plan, _) = run(root, Command::Test, &[&graph]);
    assert_eq!(plan.changed_files, ["lua/tests/consumer/hello.lua"]);
    assert_eq!(
        plan.targets,
        [
            "//tools/testing/consumer:in_graph_guard_test",
            "//tools/testing/consumer:lua_consumer_test",
        ]
    );
    assert_eq!(
        plan.json(Command::Test)["widened"][0]["reason"],
        json!("consumer fixture lua/tests/consumer/hello.lua")
    );
}

#[test]
fn a_consumer_fixture_no_rule_reads_widens_to_the_repository() {
    let dir = fixture_repo();
    let root = dir.path();
    write(root, "lua/tests/consumer/hello.lua", "print(2)\n").unwrap();
    let graph = fixture_graph(false);
    let (plan, _) = run(root, Command::Test, &[&graph]);
    assert_eq!(
        plan.targets,
        [
            "//tools/testing/consumer:go_consumer_test",
            "//tools/testing/consumer:in_graph_guard_test",
            "//tools/testing/consumer:lib_test",
            "//tools/testing/consumer:lua_consumer_test",
        ]
    );
    assert_eq!(
        plan.json(Command::Test)["widened"],
        json!([{
            "scope": "//...",
            "reason": "consumer fixture lua/tests/consumer/hello.lua, and no rule reads its snapshot",
        }])
    );
}

#[test]
fn an_unowned_file_under_a_package_without_rules_selects_nothing() {
    let dir = repo();
    let root = dir.path();
    drop(dx_test_git::git_ok(
        root,
        root,
        &["checkout", "--quiet", "main"],
    ));
    write(root, "vendored/BUILD.bazel", "").unwrap();
    write(root, "vendored/notes.txt", "a\n").unwrap();
    dx_test_git::commit_all(root, root, "vendored");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["checkout", "--quiet", "-B", "topic"],
    ));
    write(root, "vendored/notes.txt", "b\n").unwrap();
    let graph = graph();
    let (plan, _) = run(root, Command::Test, &[&graph]);
    assert!(plan.empty(), "{:?}", plan.targets);
    assert_eq!(plan.json(Command::Test)["widened"], json!([]));
}

#[test]
fn a_change_only_under_an_excluded_package_selects_nothing() {
    let dir = dx_test_scratch::tempdir("dx-cli-");
    let root = dir.path();
    dx_test_git::init_main(root, root);
    write(root, "MODULE.bazel", "module(name = \"x\")\n").unwrap();
    write(
        root,
        "dx.toml",
        "schema_version = 1\n[scope]\nexclude = [\"//a/...\"]\n",
    )
    .unwrap();
    write(root, "a/BUILD.bazel", "").unwrap();
    write(root, "a/a.txt", "a\n").unwrap();
    dx_test_git::commit_all(root, root, "base");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["checkout", "--quiet", "-b", "topic"],
    ));
    write(root, "a/a.txt", "changed\n").unwrap();
    let graph = graph();
    for command in [Command::Build, Command::Test, Command::Check, Command::Lint] {
        let (plan, runner) = run(root, command, &[&graph]);
        assert!(plan.targets.is_empty(), "{command:?}: {:?}", plan.targets);
        assert!(plan.tests.is_empty(), "{command:?}");
        assert_eq!(runner.expressions.borrow().len(), 1, "no tests query");
    }
}

#[test]
fn tests_come_from_the_graph_and_check_adds_a_test_list() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = graph();
    let (plan, runner) = run(dir.path(), Command::Test, &[&graph]);
    assert_eq!(plan.targets, ["//a:t"]);
    assert_eq!(runner.expressions.borrow().len(), 1, "only the graph query");

    let (plan_16, runner_2) = run(dir.path(), Command::Check, &[&graph]);
    assert_eq!(plan_16.targets, ["//a:lib", "//a:t"]);
    assert_eq!(plan_16.tests, ["//a:t"]);
    assert_eq!(
        runner_2.expressions.borrow().len(),
        1,
        "only the graph query"
    );
}

#[test]
fn check_scopes_generate_to_changed_packages_and_format_to_owners() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = graph();
    let (plan, _) = run(dir.path(), Command::Check, &[&graph]);
    assert_eq!(plan.targets, ["//a:lib", "//a:t"]);
    assert_eq!(plan.generate, ["//a:all"]);
    assert_eq!(plan.format, ["//a:lib"]);
}

#[test]
fn format_selects_owners_and_lint_adds_their_direct_users() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let (plan, _) = run(dir.path(), Command::Format, &[&graph()]);
    assert_eq!(plan.targets, ["//a:lib"]);
    let (plan_15, _) = run(dir.path(), Command::Lint, &[&graph()]);
    assert_eq!(plan_15.targets, ["//a:lib", "//a:t"]);
    let (plan_14, _) = run(dir.path(), Command::Typecheck, &[&graph()]);
    assert_eq!(plan_14.targets, ["//a:lib", "//a:t"]);
}

#[test]
fn check_lints_a_changed_library_and_its_direct_dependents_and_typechecks_all_users() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = rules_graph(&[
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:unit", "ruleClass": "rust_test", "ruleInput": ["//a:lib"],
            "attribute": [{"name": "crate", "stringValue": "//a:lib"}]}),
        json!({"name": "//a:bin", "ruleInput": ["//a:lib"]}),
        json!({"name": "//a:t", "ruleClass": "sh_test", "ruleInput": ["//a:bin"]}),
    ]);
    let (plan, _) = run(dir.path(), Command::Check, &[&graph]);
    assert_eq!(plan.targets, ["//a:bin", "//a:lib", "//a:t", "//a:unit"]);
    assert_eq!(plan.tests, ["//a:t", "//a:unit"]);
    assert_eq!(plan.format, ["//a:lib", "//a:unit"]);
    assert_eq!(plan.lint, ["//a:bin", "//a:lib", "//a:unit"]);
    let (plan_13, _) = run(dir.path(), Command::Lint, &[&graph]);
    assert_eq!(plan_13.targets, ["//a:bin", "//a:lib", "//a:unit"]);
}

#[test]
fn closure_lint_scope_reaches_users_two_hops_from_a_change() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = rules_graph(&[
        json!({"name": "//a:a", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//b:b", "ruleInput": ["//a:a"]}),
        json!({"name": "//c:c", "ruleInput": ["//b:b"]}),
    ]);
    let (plan, _) = run(dir.path(), Command::Lint, &[&graph]);
    assert_eq!(plan.targets, ["//a:a", "//b:b"]);
    let (plan_12, _) = run_linting(dir.path(), Command::Lint, LintScope::Dependents, &[&graph]);
    assert_eq!(plan_12.targets, ["//a:a", "//b:b", "//c:c"]);
    let (plan_11, _) = run(dir.path(), Command::Check, &[&graph]);
    assert_eq!(plan_11.lint, ["//a:a", "//b:b"]);
    let (plan_10, _) = run_linting(dir.path(), Command::Check, LintScope::Dependents, &[&graph]);
    assert_eq!(plan_10.format, ["//a:a"]);
    assert_eq!(plan_10.lint, ["//a:a", "//b:b", "//c:c"]);
    assert_eq!(plan_10.targets, ["//a:a", "//b:b", "//c:c"]);
}

#[test]
fn quality_scopes_skip_rules_that_cannot_report_while_tests_keep_them() {
    let graph = quality_graph();
    let leaf_format = ["//app:leaf", "//app:leaf_test", "//app:stamp_test"];
    let leaf_closure = [
        "//app:bin",
        "//app:leaf",
        "//app:leaf_test",
        "//app:stamp_test",
    ];
    let shared_format = ["//app:stamp_test", "//lib:shared", "//lib:shared_test"];
    let shared_direct = [
        "//app:leaf",
        "//app:stamp_test",
        "//lib:shared",
        "//lib:shared_test",
    ];
    let shared_closure = [
        "//app:bin",
        "//app:leaf",
        "//app:leaf_test",
        "//app:stamp_test",
        "//lib:shared",
        "//lib:shared_test",
    ];
    let leaf_tests = ["//app:leaf_test", "//app:stamp_test"];
    let shared_tests = ["//app:leaf_test", "//app:stamp_test", "//lib:shared_test"];
    let cases = [
        Case {
            changed: "a/b.txt",
            format: &leaf_format,
            lint: &leaf_closure,
            scope: LintScope::DirectUsers,
            tests: &leaf_tests,
            typecheck: &leaf_closure,
        },
        Case {
            changed: "a/b.txt",
            format: &leaf_format,
            lint: &leaf_closure,
            scope: LintScope::Dependents,
            tests: &leaf_tests,
            typecheck: &leaf_closure,
        },
        Case {
            changed: "a/a.txt",
            format: &shared_format,
            lint: &shared_direct,
            scope: LintScope::DirectUsers,
            tests: &shared_tests,
            typecheck: &shared_closure,
        },
        Case {
            changed: "a/a.txt",
            format: &shared_format,
            lint: &shared_closure,
            scope: LintScope::Dependents,
            tests: &shared_tests,
            typecheck: &shared_closure,
        },
    ];
    for Case {
        changed,
        scope,
        format,
        lint,
        typecheck,
        tests,
    } in cases
    {
        let dir = repo();
        write(dir.path(), changed, "changed\n").unwrap();
        let (plan, _) = run_linting(dir.path(), Command::Check, scope, &[&graph]);
        assert_eq!(plan.format, format, "{changed} {scope:?}");
        assert_eq!(plan.lint, lint, "{changed} {scope:?}");
        assert_eq!(plan.typecheck, typecheck, "{changed} {scope:?}");
        assert_eq!(plan.tests, tests, "{changed} {scope:?}");
        assert!(
            plan.targets.contains(&"//docs:api".to_owned()),
            "{:?}",
            plan.targets
        );
        let (standalone, _) = run(dir.path(), Command::Typecheck, &[&graph]);
        assert_eq!(standalone.targets, typecheck, "{changed}");
    }
}

#[test]
fn manual_owners_and_dependents_are_left_out_and_a_non_manual_wrapper_is_kept() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let manual = json!([{"name": "tags", "stringListValue": ["manual"]}]);
    let graph = rules_graph(&[
        json!({"name": "//a:hand", "ruleInput": ["//a:a.txt"], "attribute": manual}),
        json!({"name": "//a:wrapper_test", "ruleClass": "sh_test", "ruleInput": ["//a:hand"]}),
        json!({"name": "//a:hand_test", "ruleClass": "sh_test", "ruleInput": ["//a:a.txt"], "attribute": manual}),
    ]);
    for command in [Command::Build, Command::Test, Command::Check] {
        let (plan, _) = run(dir.path(), command, &[&graph]);
        assert_eq!(plan.targets, ["//a:wrapper_test"], "{command:?}");
    }
    let (check, _) = run(dir.path(), Command::Check, &[&graph]);
    assert_eq!(check.tests, ["//a:wrapper_test"]);
    assert!(check.format.is_empty(), "{:?}", check.format);
    assert_eq!(check.lint, ["//a:wrapper_test"]);
}

#[test]
fn a_manual_target_named_on_the_command_line_is_still_selected() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let manual = json!([{"name": "tags", "stringListValue": ["manual"]}]);
    let graph = rules_graph(&[
        json!({"name": "//a:hand", "ruleInput": ["//a:a.txt"], "attribute": manual}),
        json!({"name": "//a:hand_test", "ruleClass": "sh_test", "ruleInput": ["//a:a.txt"], "attribute": manual}),
        json!({"name": "//a:wrapper_test", "ruleClass": "sh_test", "ruleInput": ["//a:hand"]}),
    ]);
    let named = vec!["//a:hand".to_owned(), "//a:hand_test".to_owned()];
    let (plan, _) = run_naming(
        dir.path(),
        Command::Build,
        LintScope::DirectUsers,
        &[],
        &named,
        &[&graph],
    );
    assert_eq!(
        plan.targets,
        ["//a:hand", "//a:hand_test", "//a:wrapper_test"]
    );
    let (tests, _) = run_naming(
        dir.path(),
        Command::Test,
        LintScope::DirectUsers,
        &[],
        &named,
        &[&graph],
    );
    assert_eq!(tests.targets, ["//a:hand_test", "//a:wrapper_test"]);
}

#[test]
fn a_bazelrc_global_widens_lint_and_tests() {
    let dir = repo();
    let root = dir.path();
    write(root, ".bazelrc", "build --extra_toolchains=//a:policy\n").unwrap();
    dx_test_git::commit_all(root, root, "policy");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["branch", "--force", "main"],
    ));
    write(root, "a/a.txt", "changed\n").unwrap();
    let graph = rules_graph(&[
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:policy", "ruleInput": ["//a:lib"]}),
    ]);
    let (plan, _) = run(root, Command::Check, &[&graph]);
    assert_eq!(
        plan.widened[0].reason,
        "changed files reach //a:policy, which bazelrc flags use"
    );
    assert_eq!(plan.targets, ["//a:lib", "//a:policy"]);
    assert_eq!(plan.lint, ["//..."]);
    assert_eq!(plan.tests, Vec::<String>::new());
    let (plan_8, _) = run(root, Command::Lint, &[&graph]);
    assert_eq!(plan_8.targets, ["//..."]);
    let (plan_7, _) = run(root, Command::Test, &[&graph]);
    assert_eq!(plan_7.targets, Vec::<String>::new());
}

#[test]
fn a_reached_toolchain_selects_the_users_of_its_type() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let graph = rules_graph(&[
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:type", "ruleClass": "toolchain_type"}),
        json!({"name": "//a:tc", "ruleClass": "toolchain", "ruleInput": ["//a:lib", "//a:type"]}),
        json!({"name": "//b:other_test", "ruleClass": "sh_test", "ruleInput": ["//b:b.txt"]}),
        json!({"name": "//b:tool_test", "ruleClass": "sh_test", "ruleInput": ["//a:type"]}),
    ]);
    let toolchain = rules_graph(&[json!({"name": "//a:tc", "ruleClass": "toolchain",
        "attribute": [{"name": "toolchain_type", "stringValue": "//a:type"}]})]);
    let users = "//a:tc\n//a:type\n//b:tool_test\n";
    let answers = [graph.as_str(), toolchain.as_str(), users];
    let (plan, runner) = run(root, Command::Check, &answers);
    assert_eq!(
        runner.expressions.borrow()[1..],
        [
            r#"kind(toolchain, "//a:tc")"#,
            r#"kind(rule, rdeps(//..., set("//a:type") + kind("^toolchain_type rule$", deps(set("//a:type"))))) intersect //..."#,
        ]
    );
    assert_eq!(
        plan.widened,
        [WidenedScope {
            scope: "rdeps(//..., //a:type)".to_owned(),
            reason: "changed files reach toolchain //a:tc".to_owned(),
            repos: vec!["//a:type".to_owned()],
        }]
    );
    assert_eq!(
        plan.targets,
        ["//a:lib", "//a:tc", "//a:type", "//b:tool_test"]
    );
    assert_eq!(
        plan.lint,
        ["//a:lib", "//a:tc", "//a:type", "//b:tool_test"]
    );
    assert_eq!(plan.tests, ["//b:tool_test"]);
    let cached = [graph.as_str(), toolchain.as_str()];
    let (lint, _) = run(root, Command::Lint, &cached);
    assert_eq!(
        lint.targets,
        ["//a:lib", "//a:tc", "//a:type", "//b:tool_test"]
    );
    let (tests, _) = run(root, Command::Test, &cached);
    assert_eq!(tests.targets, ["//b:tool_test"]);
}

#[test]
fn an_aspect_tool_widens_lint_but_tests_stay_with_the_graph() {
    let dir = repo();
    let root = dir.path();
    write(
        root,
        "lint/aspect.bzl",
        "lint_aspect = aspect(attrs = {\"_tool\": attr.label(default = \"//a:tool\")})\n",
    )
    .unwrap();
    dx_test_git::commit_all(root, root, "aspect");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["branch", "--force", "main"],
    ));
    write(root, "a/a.txt", "changed\n").unwrap();
    let graph = rules_graph(&[
        json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:tool", "ruleInput": ["//a:lib"]}),
        json!({"name": "//a:tool_test", "ruleClass": "sh_test", "ruleInput": ["//a:tool"]}),
        json!({"name": "//b:other", "ruleInput": ["//b:b.txt"]}),
        json!({"name": "//b:other_test", "ruleClass": "sh_test", "ruleInput": ["//b:other"]}),
    ]);
    let aspects = ["//lint:aspect.bzl%lint_aspect".to_owned()];
    let run =
        |command| run_with_aspects(root, command, LintScope::DirectUsers, &aspects, &[&graph]).0;
    let plan = run(Command::Test);
    assert_eq!(plan.targets, ["//a:tool_test"]);
    assert!(plan.widened.is_empty(), "{:?}", plan.widened);
    let plan_6 = run(Command::Build);
    assert_eq!(plan_6.targets, ["//a:lib", "//a:tool", "//a:tool_test"]);
    let plan_5 = run(Command::Check);
    assert_eq!(plan_5.tests, ["//a:tool_test"]);
    assert!(!plan_5.whole_repo);
    assert_eq!(plan_5.lint, ["//..."]);
    assert_eq!(plan_5.format, ["//..."]);
    assert_eq!(plan_5.targets, ["//..."]);
    assert_eq!(
        plan_5.widened,
        [WidenedScope {
            scope: "//...".to_owned(),
            reason: "changed files reach //a:tool, which aspects use".to_owned(),
            repos: Vec::new(),
        }]
    );
    let plan_4 = run(Command::Lint);
    assert_eq!(plan_4.targets, ["//..."]);
}

#[test]
fn a_changed_quality_aspect_widens_only_the_rule_kinds_it_checks() {
    let rust_lint = "@rules_dx//rust/private/quality:rust.bzl%real_rust_lint_aspect";
    let python_lint = "@rules_dx//python/private/quality:python.bzl%real_python_lint_aspect";
    let rust = vec!["//rs:gen", "//rs:lib", "//rs:lib_test"];
    let python = vec!["//py:lib"];
    let cases = [
        (
            "rust/private/quality/rust_clippy.bzl",
            "kind('^(rust_library|rust_test) rule$', //...)",
            rust,
        ),
        (
            "python/private/quality/python.bzl",
            "kind('^(py_library) rule$', //...)",
            python,
        ),
    ];
    for (changed, scope, selected) in cases {
        let dir = repo();
        let root = dir.path();
        write(root, "MODULE.bazel", "module(name = \"rules_dx\")\n").unwrap();
        write(
            root,
            "rust/private/quality/rust.bzl",
            "load(\"//rust/private/quality:rust_clippy.bzl\", \"CLIPPY\")\n",
        )
        .unwrap();
        write(root, "rust/private/quality/rust_clippy.bzl", "CLIPPY = 1\n").unwrap();
        write(root, "python/private/quality/python.bzl", "PY = 1\n").unwrap();
        dx_test_git::commit_all(root, root, "aspects");
        drop(dx_test_git::git_ok(
            root,
            root,
            &["branch", "--force", "main"],
        ));
        write(root, changed, "CHANGED = 1\n").unwrap();
        let graph = rules_graph(&[
            json!({"name": "//rs:lib", "ruleClass": "rust_library", "ruleInput": ["//rs:lib.rs"]}),
            json!({"name": "//rs:gen", "ruleClass": "rust_library", "ruleInput": ["//rs:gen_srcs"]}),
            json!({"name": "//rs:lib_test", "ruleClass": "rust_test", "ruleInput": ["//rs:lib", "//rs:test.rs"]}),
            json!({"name": "//rs:skipped", "ruleClass": "rust_library", "ruleInput": ["//rs:skipped.rs"], "attribute": [{"name": "tags", "stringListValue": ["manual"]}]}),
            json!({"name": "//py:lib", "ruleClass": "py_library", "ruleInput": ["//py:a.py"]}),
            json!({"name": "//sh:tool", "ruleClass": "sh_binary", "ruleInput": ["//sh:tool.sh"]}),
            json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        ]);
        let aspects = [rust_lint.to_owned(), python_lint.to_owned()];
        for command in [Command::Lint, Command::Check] {
            let plan =
                run_with_aspects(root, command, LintScope::DirectUsers, &aspects, &[&graph]).0;
            assert!(!plan.whole_repo, "{changed} {command:?}");
            assert_eq!(plan.targets, selected, "{changed} {command:?}");
            assert_eq!(
                plan.widened,
                [WidenedScope {
                    scope: scope.to_owned(),
                    reason: format!("aspect input {changed}"),
                    repos: Vec::new(),
                }],
                "{changed} {command:?}"
            );
            if command == Command::Check {
                assert_eq!(plan.format, selected, "{changed}");
                assert_eq!(plan.lint, selected, "{changed}");
                assert_eq!(plan.typecheck, selected, "{changed}");
            }
        }
    }
}
