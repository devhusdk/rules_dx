use super::Answer;
use crate::resolve::rule_graph::{
    EXPRESSION, MAIN_EXPRESSION, MAIN_ROOT_EXPRESSION, ROOT_EXPRESSION, RuleGraph, full_graph_argv,
    is_graph_query,
};
use core::cell::RefCell;
use dx_testing::cli::{graph_rule_of_kind, graph_stdout, strings};

const HUB_DX: &str = "@@+dx_prebuilt+dx_prebuilt//:dx";

const HUB_LUA_LOCK: &str = "@@+dx_prebuilt+dx_prebuilt//dx:lua_lock";

const HUB_PERL_LOCK: &str = "@@+dx_prebuilt+dx_prebuilt//dx:perl_lock";

fn load_in(module: &str, lines: &[String]) -> (RuleGraph, Vec<String>) {
    let scratch = dx_test_scratch::tempdir("dx-resolve-rule-graph-");
    dx_test_scratch::write(scratch.path(), "MODULE.bazel", module).expect("MODULE.bazel");
    let answer = Answer {
        code: Some(0i32),
        stdout: graph_stdout(lines).into_bytes(),
        argv: RefCell::new(Vec::new()),
    };
    let graph = RuleGraph::load(scratch.path(), &answer, &[]).expect("graph");
    let argv = answer.argv.borrow()[0].clone();
    assert!(is_graph_query(&argv), "{argv:?}");
    (graph, argv)
}

#[test]
fn a_rules_dx_root_follows_the_dx_prebuilt_alias_back_to_the_source_built_dx() {
    let (graph, argv) = load_in(
        "module(name = \"rules_dx\")\n",
        &[
            graph_rule_of_kind("//cli/cli:dx", "rust_binary", &["//cli/cli:main.rs"], &[]),
            graph_rule_of_kind("//cli/prebuilt:guard_stub", "cc_binary", &[], &[]),
            graph_rule_of_kind("//go:lint_test", "sh_test", &[HUB_DX], &[]),
            graph_rule_of_kind("//other:t", "sh_test", &["//other:o.txt"], &[]),
            graph_rule_of_kind(
                HUB_DX,
                "alias",
                &[
                    "//cli/prebuilt:guard_stub",
                    "//cli/cli:dx",
                    "@@+dx_prebuilt+dx_prebuilt//:helper",
                ],
                &[],
            ),
            graph_rule_of_kind(
                "@@+dx_prebuilt+dx_prebuilt//:helper",
                "alias",
                &["@@other+//:tool"],
                &[],
            ),
            graph_rule_of_kind(
                "//lua/private/tools/lock:lua_lock",
                "rust_binary",
                &["//lua/private/tools/lock:src/main.rs"],
                &[],
            ),
            graph_rule_of_kind(
                HUB_LUA_LOCK,
                "alias",
                &[
                    "//cli/prebuilt:guard_stub",
                    "//lua/private/tools/lock:lua_lock",
                ],
                &[],
            ),
            graph_rule_of_kind(
                "//lua/private/tools/lock:lock",
                "_dx_subcommand",
                &[HUB_LUA_LOCK],
                &[],
            ),
            graph_rule_of_kind(
                "//lua/tests:lock_test",
                "sh_test",
                &["//lua/private/tools/lock:lock"],
                &[],
            ),
            graph_rule_of_kind(
                "//perl/private/tools/lock:perl_lock",
                "rust_binary",
                &["//perl/private/tools/lock:src/main.rs"],
                &[],
            ),
            graph_rule_of_kind(
                HUB_PERL_LOCK,
                "alias",
                &[
                    "//cli/prebuilt:guard_stub",
                    "//perl/private/tools/lock:perl_lock",
                ],
                &[],
            ),
            graph_rule_of_kind(
                "//perl/private/tools/lock:lock",
                "_dx_subcommand",
                &[HUB_PERL_LOCK],
                &[],
            ),
        ],
    );
    assert_eq!(argv.last().map(String::as_str), Some(ROOT_EXPRESSION));
    assert_eq!(
        graph.affected(&strings(&["//cli/cli:main.rs"])),
        ["//cli/cli:dx", "//go:lint_test"]
    );
    assert_eq!(
        graph.affected(&strings(&["//lua/private/tools/lock:src/main.rs"])),
        [
            "//lua/private/tools/lock:lock",
            "//lua/private/tools/lock:lua_lock",
            "//lua/tests:lock_test"
        ]
    );
    assert_eq!(
        graph.affected(&strings(&["//perl/private/tools/lock:src/main.rs"])),
        [
            "//perl/private/tools/lock:lock",
            "//perl/private/tools/lock:perl_lock"
        ]
    );
    assert_eq!(
        graph.affected_tests(&strings(&["//cli/cli:dx"]), &strings(&["//go:lint_test"])),
        ["//go:lint_test"]
    );
    assert_eq!(
        graph.affected(&strings(&["@@other+//:tool"])),
        ["//go:lint_test"]
    );
    assert!(
        !graph.inputs.keys().any(|rule| rule.starts_with('@')),
        "{:?}",
        graph.inputs.keys()
    );
}

#[test]
fn a_consumer_neither_queries_nor_follows_the_dx_prebuilt_hub() {
    let (graph, argv) = load_in(
        "module(name = \"w\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n",
        &[graph_rule_of_kind("//app:t", "sh_test", &[HUB_DX], &[])],
    );
    assert_eq!(argv.last().map(String::as_str), Some(EXPRESSION));
    assert!(
        !argv.iter().any(|arg| arg.contains("dx_prebuilt")),
        "{argv:?}"
    );
    assert_eq!(
        graph.affected(&strings(&["//cli/cli:dx"])),
        Vec::<String>::new()
    );
    assert_eq!(graph.affected(&strings(&[HUB_DX])), ["//app:t"]);
}

#[test]
fn the_main_graph_queries_main_rules_and_names_its_full_graph() {
    for (module, main, full) in [
        (
            "module(name = \"rules_dx\")\n",
            MAIN_ROOT_EXPRESSION,
            ROOT_EXPRESSION,
        ),
        ("module(name = \"w\")\n", MAIN_EXPRESSION, EXPRESSION),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-resolve-rule-graph-main-");
        dx_test_scratch::write(scratch.path(), "MODULE.bazel", module).expect("MODULE.bazel");
        let answer = Answer {
            code: Some(0i32),
            stdout: graph_stdout(&[graph_rule_of_kind(
                "//app:lib",
                "py_library",
                &["//app:a.py"],
                &[],
            )])
            .into_bytes(),
            argv: RefCell::new(Vec::new()),
        };
        let graph = RuleGraph::load_main(scratch.path(), &answer, &[]).expect("graph");
        assert_eq!(graph.file_owners(&strings(&["//app:a.py"])), ["//app:lib"]);
        let argv = answer.argv.borrow()[0].clone();
        assert_eq!(argv.last().map(String::as_str), Some(main));
        assert!(!is_graph_query(&argv), "{argv:?}");
        let named = full_graph_argv(&argv).expect("a main graph query");
        assert!(is_graph_query(&named), "{named:?}");
        assert_eq!(named.last().map(String::as_str), Some(full));
        assert_eq!(
            named.split_last().map(|(_, head)| head),
            argv.split_last().map(|(_, head)| head)
        );
        assert_eq!(full_graph_argv(&named), None);
    }
}
