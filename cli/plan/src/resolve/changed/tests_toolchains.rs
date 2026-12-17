use super::baseline::{Baseline, ModuleState};
use super::repo_digest::RepoDigests;
use super::tests_support::{graph_with_kinds, resolve_affected};
use super::types::WidenedScope;
use crate::resolve::{FakeQuery, QueryResult};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_testing::cli::strings;

const PYTHON_TYPE: &str = "@bazel_tools//tools/python:toolchain_type";
const CC_TYPE: &str = "@bazel_tools//tools/cpp:toolchain_type";
const RUST_TYPE: &str = "@rules_rust//rust:toolchain_type";

pub(super) fn toolchain(name: &str, toolchain_type: &str, implementation: &str) -> String {
    serde_json::json!({"type": "RULE", "rule": {
        "name": name,
        "ruleClass": "toolchain",
        "attribute": [
            {"name": "toolchain", "type": "STRING", "stringValue": implementation},
            {"name": "toolchain_type", "type": "LABEL", "stringValue": toolchain_type},
        ],
    }})
    .to_string()
}

fn registered() -> QueryResult {
    FakeQuery::ok(
        &[
            toolchain(
                "@python_interpreters//:python_3_13_linux",
                PYTHON_TYPE,
                "@@rules_py++python_interpreters+python_3_13_linux//:runtime",
            ),
            toolchain(
                "@dx_cc_toolchains//:gcc_linux",
                CC_TYPE,
                "@dx_gcc_linux//:cc_toolchain",
            ),
        ]
        .join("\n"),
    )
}

fn base() -> Baseline {
    let repos = [
        "+bazel_version+dx_bazel_version",
        "+cc+dx_cc_toolchains",
        "+cc+dx_gcc_linux",
        "rules_py+",
        "rules_py++python_interpreters+python_3_13_linux",
        "rules_py++python_interpreters+python_interpreters",
    ];
    Baseline {
        module: ModuleState {
            environ: None,
            mapping: BTreeMap::from([
                (
                    "dx_cc_toolchains".to_owned(),
                    "+cc+dx_cc_toolchains".to_owned(),
                ),
                (
                    "python_interpreters".to_owned(),
                    "rules_py++python_interpreters+python_interpreters".to_owned(),
                ),
                ("rules_py".to_owned(), "rules_py+".to_owned()),
            ]),
            registrations: strings(&[
                "register_toolchains(\"@dx_cc_toolchains//:all\")",
                "register_toolchains( \"@python_interpreters//:all\", \"//toolchains:all\", )",
            ]),
            repos: RepoDigests::from_map(
                repos
                    .iter()
                    .map(|repo| ((*repo).to_owned(), "1".to_owned()))
                    .collect(),
            ),
        },
        ..Baseline::default()
    }
}

fn rules() -> QueryResult {
    graph_with_kinds(&[
        ("//py:app_test", "py_test", &["//py:app.py"]),
        ("//cc:z_test", "cc_test", &["//cc:z.cc"]),
        (
            "//py:uses_rules_py_test",
            "sh_test",
            &["@rules_py//py:defs"],
        ),
    ])
}

fn select(
    changed: &str,
    outputs: Vec<QueryResult>,
) -> (Vec<String>, Vec<WidenedScope>, Vec<String>) {
    let scratch = dx_test_scratch::tempdir("dx-changed-toolchain-");
    let query = FakeQuery::new(outputs);
    let selection = resolve_affected(
        &[],
        &BTreeSet::from([changed.to_owned()]),
        scratch.path(),
        &query,
        &[],
        &[],
        Some(&base()),
    )
    .expect("changed repo resolves");
    let graph = selection.graph.as_ref().expect("graph");
    (
        graph.affected(&selection.targets),
        selection.widened,
        query.expressions(),
    )
}

#[test]
fn a_changed_toolchain_module_selects_the_users_of_its_toolchain_types() {
    let (affected, widened, expressions) = select(
        "rules_py+",
        vec![rules(), registered(), FakeQuery::ok("//py:app_test\n")],
    );
    assert_eq!(
        affected,
        strings(&["//py:app_test", "//py:uses_rules_py_test"])
    );
    assert!(
        widened.contains(&WidenedScope {
            reason:
                "changed external repos reach toolchain @python_interpreters//:python_3_13_linux"
                    .to_owned(),
            repos: strings(&[PYTHON_TYPE]),
            scope: format!("rdeps(//..., {PYTHON_TYPE})"),
        })
    );
    assert_eq!(
        expressions[1],
        "kind(toolchain, \"@dx_cc_toolchains//:all\" + \"@python_interpreters//:all\")"
    );
    assert_eq!(
        expressions[2],
        format!(
            "kind(rule, rdeps(//..., set(\"{PYTHON_TYPE}\") + kind(\"^toolchain_type rule$\", deps(set(\"{PYTHON_TYPE}\"))))) intersect //..."
        )
    );
}

#[test]
fn a_changed_implementation_repo_selects_the_users_of_its_toolchain_type() {
    let (affected, widened, _) = select(
        "+cc+dx_gcc_linux",
        vec![rules(), registered(), FakeQuery::ok("//cc:z_test\n")],
    );
    assert_eq!(affected, strings(&["//cc:z_test"]));
    assert!(widened.iter().all(|entry| entry.scope != "//..."));
}

#[test]
fn an_unrelated_root_extension_repo_reaches_no_toolchain() {
    let (affected, widened, expressions) = select(
        "+bazel_version+dx_bazel_version",
        vec![rules(), registered()],
    );
    assert_eq!(affected, Vec::<String>::new());
    assert_eq!(expressions.len(), 2);
    assert!(widened.iter().all(|entry| entry.scope != "//..."));
}

#[test]
fn a_failed_toolchain_query_runs_everything() {
    let (_, widened, _) = select(
        "rules_py+",
        vec![rules(), FakeQuery::failed("ERROR: no such package\n")],
    );
    assert!(widened.iter().any(|entry| {
        entry.scope == "//..."
            && entry
                .reason
                .starts_with("cannot list the users of changed toolchains")
    }));
}

#[test]
fn an_in_repo_toolchain_that_needs_a_changed_type_selects_the_users_of_its_own_type() {
    let graph = graph_with_kinds(&[
        ("//cc:z_test", "cc_test", &["//cc:z.cc"]),
        ("//rs:app_test", "rust_test", &["//rs:app.rs"]),
        (
            "//toolchains:rust_linux",
            "toolchain",
            &["//toolchains:rust_linux_impl"],
        ),
        (
            "//toolchains:rust_linux_impl",
            "rust_toolchain",
            &["//toolchains:rustc"],
        ),
    ]);
    let (affected, widened, expressions) = select(
        "+cc+dx_gcc_linux",
        vec![
            graph,
            registered(),
            FakeQuery::ok("//cc:z_test\n//toolchains:rust_linux\n//toolchains:rust_linux_impl\n"),
            FakeQuery::ok(&toolchain(
                "//toolchains:rust_linux",
                RUST_TYPE,
                "//toolchains:rust_linux_impl",
            )),
            FakeQuery::ok("//rs:app_test\n"),
        ],
    );
    assert!(
        affected.contains(&"//rs:app_test".to_owned()),
        "{affected:?}"
    );
    assert!(affected.contains(&"//cc:z_test".to_owned()), "{affected:?}");
    assert_eq!(
        expressions[3],
        "kind(toolchain, \"//toolchains:rust_linux\")"
    );
    assert!(widened.contains(&WidenedScope {
        reason: format!("users of {CC_TYPE} reach toolchain //toolchains:rust_linux"),
        repos: strings(&[RUST_TYPE]),
        scope: format!("rdeps(//..., {RUST_TYPE})"),
    }));
    assert!(widened.iter().all(|entry| entry.scope != "//..."));
}
