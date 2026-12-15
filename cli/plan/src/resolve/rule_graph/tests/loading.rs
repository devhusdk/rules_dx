use super::Answer;
use crate::resolve::rule_graph::RuleGraph;
use crate::resolve::{QueryResult, QueryRunner, ResolveError};
use alloc::sync::Arc;
use core::cell::RefCell;
use dx_testing::cli::{graph_rule as rule, strings};
use std::path::Path;

#[test]
fn query_stays_inside_the_workspace_and_keeps_implicit_and_tool_deps() {
    let answer = Answer {
        code: Some(0i32),
        stdout: Vec::new(),
        argv: RefCell::new(Vec::new()),
    };
    let _unused =
        RuleGraph::load(Path::new("/w"), &answer, &strings(&["--output_base=/o"])).expect("graph");
    let argv = answer.argv.borrow()[0].clone();
    assert!(argv.contains(&"--keep_going".to_owned()), "{argv:?}");
    for flag in ["--noimplicit_deps", "--notool_deps"] {
        assert!(!argv.contains(&flag.to_owned()), "{flag}: {argv:?}");
    }
    assert!(argv.contains(&"--output_base=/o".to_owned()));
    assert_eq!(
        argv.last().map(String::as_str),
        Some("kind('rule', deps(//...))")
    );
    assert!(!argv.iter().any(|arg| arg.contains("rdeps")), "{argv:?}");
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
                RuleGraph::load(Path::new("/w"), &failed, &[]),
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
            RuleGraph::load(Path::new("/w"), &Raw(bytes), &[]),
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
        RuleGraph::load(Path::new("/w"), &Missing, &[]),
        Err(ResolveError::QueryFailed {
            label: _label,
            failure: _failure
        })
    ));
}

#[test]
fn a_compacted_answer_loads_the_same_graph() {
    let lines = [
        rule("//a:lib", &["//a:a.txt", "//a:BUILD.bazel"], &[]),
        rule("//a:t", &["//a:lib"], &["premanual", "size"]),
        rule("//b:t", &["//a:lib", "@@ruby+x//:ruby"], &[]),
        rule("//c:m", &["//a:lib"], &["manual"]),
        rule("@@ruby+x//:ruby", &["//a:lib"], &[]),
        dx_testing::cli::graph_rule_with_aspect(
            "//e:subject",
            &["//e:own.py", "//tool:both"],
            &["//tool:driver", "//tool:both"],
            &["manual"],
        ),
        serde_json::json!({"type": "RULE", "rule": {
            "name": "//d:hashed",
            "ruleClass": "py_library",
            "attribute": [{"name": "$internal_attr_hash", "type": "STRING", "stringValue": "h"}],
        }})
        .to_string(),
    ];
    let raw = dx_testing::cli::graph_stdout(&lines);
    let compacted = crate::resolve::rule_graph::compact(&raw).expect("compact");
    let load = |stdout: Vec<u8>| {
        let answer = Answer {
            code: Some(0i32),
            stdout,
            argv: RefCell::new(Vec::new()),
        };
        RuleGraph::load(Path::new("/w"), &answer, &[]).expect("graph")
    };
    let (direct, packed) = (load(raw.into_bytes()), load(compacted));
    assert_eq!(direct.inputs, packed.inputs);
    assert_eq!(direct.users, packed.users);
    assert_eq!(direct.manual, packed.manual);
    assert_eq!(direct.kinds, packed.kinds);
    assert_eq!(direct.filter_tags, packed.filter_tags);
    assert_eq!(direct.test_tags, packed.test_tags);
    assert_eq!(direct.source_readers, packed.source_readers);
    assert_eq!(direct.generators, packed.generators);
    assert_eq!(direct.upstreams, packed.upstreams);
    assert_eq!(direct.opt_in, packed.opt_in);
    assert_eq!(direct.release, packed.release);
    assert_eq!(direct.digests, packed.digests);
    assert_eq!(direct.aspect_only, packed.aspect_only);
    assert_eq!(
        direct.aspect_only.get("//e:subject"),
        Some(&vec![Arc::from("//tool:driver")])
    );
    assert_eq!(direct.digests.keys().collect::<Vec<_>>(), ["//d:hashed"]);
    assert_eq!(crate::resolve::rule_graph::compact("not json\n"), None);
}

#[test]
fn a_truncated_compacted_answer_is_a_typed_failure() {
    let raw = dx_testing::cli::graph_stdout(&[rule("//a:lib", &["//a:a.txt"], &[])]);
    let mut packed = crate::resolve::rule_graph::compact(&raw).expect("compact");
    packed.truncate(packed.len() - 2);
    let answer = Answer {
        code: Some(0i32),
        stdout: packed,
        argv: RefCell::new(Vec::new()),
    };
    assert!(matches!(
        RuleGraph::load(Path::new("/w"), &answer, &[]),
        Err(ResolveError::QueryFailed {
            label: _label,
            failure: _failure
        })
    ));
}

#[test]
fn escaped_strings_and_odd_field_types_read_as_bazel_wrote_them() {
    // Escapes take the decoder's owned path instead of borrowing from the
    // line; a string or list field of another type reads as absent, and
    // only the first `size` and `tags` attributes count, as through a
    // serde_json::Value.
    let line = r#"{"type": "RULE", "rule": {
        "name": "//a:test", "ruleClass": "sh_test", "ruleClassKey": 4,
        "ruleInput": ["//a:in\"q.txt", 7, {"x": [1]}, ["//a:nested"], "//tool:aspect"],
        "ruleOutput": "//a:not_a_list",
        "attribute": [
            {"name": "tags", "type": "STRING_LIST", "stringListValue": ["no-manual", null, "release"]},
            {"name": "tags", "stringListValue": ["second"]},
            {"name": "size", "stringValue": 3},
            {"name": "size", "stringValue": "large"},
            {"name": "generator_name", "stringValue": "g\\n", "intValue": 2},
            {"name": "aspect_hints", "type": "LABEL_LIST", "stringListValue": ["//a:in\"q.txt", false],
             "selectorList": {"elements": [{"entries": [{"label": "//c:x", "stringValue": "//a:picked"}]}]}},
            {"name": "$aspect", "type": "LABEL", "stringValue": "//tool:aspect"},
            {"name": 9, "type": "LABEL", "stringValue": "//a:unnamed"}
        ]}}"#
        .replace('\n', " ");
    let records = super::super::records::json_records(&line).expect("records");
    let [record] = records.as_slice() else {
        panic!("one record, got {}", records.len());
    };
    assert_eq!(record.name, "//a:test");
    let inputs: Vec<&str> = record.inputs.iter().map(AsRef::as_ref).collect();
    assert_eq!(inputs, ["//a:in\"q.txt", "//tool:aspect"]);
    assert!(record.produced.is_empty());
    let kind = record.kind.as_ref().expect("kind");
    assert_eq!(kind.class, "sh_test");
    assert_eq!(kind.size.as_deref(), Some("medium"));
    assert_eq!(kind.tags, strings(&["no-manual", "release"]));
    assert!(record.manual, "the word manual in no-manual marks it manual");
    assert!(record.release);
    assert_eq!(record.generator.as_deref(), Some("g\\n"));
    assert_eq!(record.reads, strings(&["//a:in\"q.txt", "//a:picked"]));
    assert_eq!(record.aspect_only, vec![Arc::<str>::from("//tool:aspect")]);
}
