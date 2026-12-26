use super::Answer;
use crate::resolve::inert::query_inert;
use crate::resolve::rule_graph::RuleGraph;
use crate::resolve::{BazelPackages, QueryResult, QueryRunner, ResolveError};
use alloc::sync::Arc;
use core::cell::RefCell;
use dx_error::Location;
use dx_testing::cli::{graph_rule as rule, strings};
use std::fs;
use std::path::Path;

#[test]
fn query_loads_only_the_named_packages_and_keeps_implicit_and_tool_deps() {
    let answer = Answer {
        code: Some(0i32),
        stdout: Vec::new(),
        argv: RefCell::new(Vec::new()),
    };
    let _unused = RuleGraph::load_packages(
        Path::new("/w"),
        &answer,
        &strings(&["--output_base=/o"]),
        &strings(&["//b:x.rs", "//a:lib", "//a:sub/y.rs", "//b"]),
    )
    .expect("graph");
    let argv = answer.argv.borrow()[0].clone();
    assert!(argv.contains(&"--keep_going".to_owned()), "{argv:?}");
    for flag in ["--noimplicit_deps", "--notool_deps"] {
        assert!(!argv.contains(&flag.to_owned()), "{flag}: {argv:?}");
    }
    assert!(argv.contains(&"--output_base=/o".to_owned()));
    assert!(!argv.iter().any(|arg| arg.contains("rdeps")), "{argv:?}");
    let packages = BazelPackages::new(&[
        rule("//a:all", &[], &[]),
        rule("//a:lib", &[], &[]),
        rule("//a/sub:z", &[], &[]),
        rule("//b:x", &[], &[]),
        rule("//c:y", &[], &[]),
    ]);
    let graph = RuleGraph::load_packages(
        Path::new("/w"),
        &packages,
        &[],
        &strings(&["//b:x.rs", "//a:lib", "//a:sub/y.rs", "//b"]),
    )
    .expect("graph");
    assert_eq!(packages.expressions().len(), 1);
    assert_eq!(
        graph.inputs.keys().collect::<Vec<_>>(),
        ["//a:all", "//a:lib", "//b:x"]
    );
}

#[test]
fn an_unattributed_partial_or_failed_result_is_an_error() {
    let line = rule("//a:lib", &[], &[]);
    for code in [3i32, 7i32] {
        for stdout in [Vec::new(), line.clone().into_bytes()] {
            let failed = Answer {
                code: Some(code),
                stdout,
                argv: RefCell::new(Vec::new()),
            };
            assert!(matches!(
                RuleGraph::load_main(Path::new("/w"), &failed, &[]),
                Err(ResolveError::QueryFailed {
                    label: _label,
                    failure: _failure
                })
            ));
        }
    }
}

#[test]
fn unreadable_output_is_a_typed_failure() {
    for bytes in [vec![0xff, 0xfe], b"not json\n".to_vec()] {
        struct Raw(Vec<u8>);
        impl QueryRunner for Raw {
            fn run_query(&self, _: &[String], _: &Path) -> std::io::Result<QueryResult> {
                Ok(QueryResult {
                    code: Some(0),
                    stdout: self.0.clone(),
                    stderr: Vec::new(),
                })
            }
        }
        assert!(matches!(
            RuleGraph::load_main(Path::new("/w"), &Raw(bytes), &[]),
            Err(ResolveError::QueryFailed {
                label: _label,
                failure: _failure
            })
        ));
    }
}

#[test]
fn a_missing_bazel_is_a_launch_failure() {
    struct Missing;
    impl QueryRunner for Missing {
        fn run_query(&self, _: &[String], _: &Path) -> std::io::Result<QueryResult> {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no bazel",
            ))
        }
    }
    assert!(matches!(
        RuleGraph::load_main(Path::new("/w"), &Missing, &[]),
        Err(ResolveError::QueryFailed {
            label: _label,
            failure: _failure
        })
    ));
}

#[test]
fn escaped_strings_and_odd_field_types_read_as_bazel_wrote_them() {
    let line = r#"{"type": "RULE", "rule": {
        "name": "//a:test", "ruleClass": "sh_test", "ruleClassKey": 4,
        "ruleInput": ["//a:in\"q.txt", 7, {"x": [1]}, ["//a:nested"], "//tool:aspect"],
        "ruleOutput": "//a:not_a_list",
        "attribute": [
            {"name": "tags", "type": "STRING_LIST", "stringListValue": ["no-manual", null, "release"]},
            {"name": "tags", "stringListValue": ["second"]},
            {"name": "size", "stringValue": 3},
            {"name": "size", "stringValue": "large"},
            {"name": "upstream", "type": "LABEL_LIST", "stringListValue": ["//a:in\"q.txt", false],
             "selectorList": {"elements": [{"entries": [{"label": "//c:x", "stringValue": "//a:picked"}]}]}},
            {"name": "$aspect", "type": "LABEL", "stringValue": "//tool:aspect"},
            {"name": 9, "type": "LABEL", "stringValue": "//a:unnamed"}
        ]}}"#
        .replace('\n', " ");
    let records: Vec<_> = super::super::records::parse_records(line.as_bytes(), "q")
        .expect("records")
        .into_iter()
        .flatten()
        .collect();
    let [record] = records.as_slice() else {
        panic!("one record, got {}", records.len());
    };
    assert_eq!(record.name, "//a:test");
    let inputs: Vec<&str> = record.inputs.iter().map(AsRef::as_ref).collect();
    assert_eq!(inputs, ["//a:in\"q.txt", "//tool:aspect"]);
    assert_eq!(record.produced, Vec::<String>::new());
    let kind = record.kind.as_ref().expect("kind");
    assert_eq!(kind.class, "sh_test");
    assert_eq!(kind.size.as_deref(), Some("medium"));
    assert_eq!(kind.tags, strings(&["no-manual", "release"]));
    assert!(
        record.manual,
        "the word manual in no-manual marks it manual"
    );
    assert_eq!(record.upstream, strings(&["//a:in\"q.txt", "//a:picked"]));
    assert_eq!(record.aspect_only, vec![Arc::<str>::from("//tool:aspect")]);
}

#[test]
fn a_module_file_it_cannot_read_or_parse_is_an_error_and_not_another_root() {
    let scratch = dx_test_scratch::tempdir("dx-resolve-module-");
    let root = scratch.path();
    let module = root.join("MODULE.bazel");
    let answer = Answer {
        code: Some(0i32),
        stdout: Vec::new(),
        argv: RefCell::new(Vec::new()),
    };
    let readers: [(&str, &dyn Fn() -> Option<ResolveError>); 3] = [
        ("main graph", &|| {
            RuleGraph::load_main(root, &answer, &[]).err()
        }),
        ("package graph", &|| {
            RuleGraph::load_packages(root, &answer, &[], &strings(&["//a:lib"])).err()
        }),
        ("inert rules", &|| {
            query_inert(&strings(&["//a:lib"]), root, &answer, &[]).err()
        }),
    ];
    for (name, read) in readers {
        assert!(read().is_none(), "{name} without a module file");
    }
    let refused = |state: &str| {
        for (name, read) in readers {
            let Some(ResolveError::Config(error)) = read() else {
                panic!("{name}: a {state} module file is no error");
            };
            assert_eq!(
                error.location().map(Location::file),
                Some("MODULE.bazel"),
                "{name} {state}: {error}"
            );
        }
    };
    fs::write(&module, "module(\n").expect("broken");
    refused("broken");
    fs::remove_file(&module).expect("remove");
    fs::create_dir_all(&module).expect("folder");
    refused("unreadable");
}
