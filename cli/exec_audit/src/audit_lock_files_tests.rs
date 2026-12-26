use super::*;
use core::cell::Cell;
use dx_adopt::dependency_sets::discover;
use dx_plan::resolve::{QueryResult, UsedRepositoriesError};
use dx_test_scratch::{tempdir, write_file};
use dx_testing::cli::{graph_rule, graph_stdout, strings};
use std::io;

const MODULE: &str = r#"bazel_dep(name = "rules_jvm_external", version = "7.0")
maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.install(name = "maven", lock_file = "//:maven_install.json")
maven.install(name = "loose")
use_repo(maven, "loose", "maven")
zig = use_extension("@rules_dx//zig:extensions.bzl", "zig")
zig.lock(name = "zig_pkgs", lock = "//zig:zig.lock.json")
"#;

const MAPPING: &str = r#"{"loose": "rules_jvm_external++maven+loose", "maven": "rules_jvm_external++maven+maven", "tool": "tool+"}"#;

struct Bazel {
    calls: Cell<usize>,
    code: i32,
}

impl QueryRunner for Bazel {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.calls.set(self.calls.get() + 1);
        if argv.iter().any(|arg| arg == "dump_repo_mapping") {
            return Ok(QueryResult {
                code: Some(0),
                stderr: Vec::new(),
                stdout: MAPPING.as_bytes().to_vec(),
            });
        }
        let stdout = graph_stdout(&[
            graph_rule(
                "//app:both",
                &["@maven//:guava", "@loose//:x", "@tool//:all"],
                &[],
            ),
            graph_rule("@tool//:all", &["@@tool+mac//:bin"], &[]),
            graph_rule("//app:none", &[], &[]),
        ]);
        Ok(QueryResult {
            code: Some(self.code),
            stderr: b"ERROR: Evaluation of query \"x\" failed: errors were encountered while computing transitive closure\n".to_vec(),
            stdout: stdout.into_bytes(),
        })
    }
}

struct Case<'case> {
    calls: usize,
    lines: &'case [&'case str],
    note: Option<&'case str>,
    scopes: &'case [&'case str],
    selected: &'case [&'case str],
}

const GAPS: &str = "no dependency set: @loose (used by //app:both); sets the scope may use (MODULE.bazel has no use_repo for them): zig_pkgs; repositories Bazel has not downloaded: @@tool+mac (used by @tool//:all)";

#[test]
fn a_target_scope_names_its_lock_files_and_every_gap() {
    let workspace = tempdir("audit-lock-files-");
    write_file(workspace.path(), "MODULE.bazel", MODULE);
    let registry = discover(MODULE, &|_: &str| Err(io::ErrorKind::NotFound.into()))
        .expect("module loads")
        .expect("sets");
    let unselected = format!(
        "not checked: used but not selected (add the set name as a scope): maven_install.json (set maven, used by //app:both); {GAPS}"
    );
    let selected = format!("not checked: {GAPS}");
    let gone = "not checked: scopes that match no target: //app:gone";
    let gone_and_unselected = unselected.replacen("not checked:", &format!("{gone};"), 1);
    let uses = "//app:both uses maven_install.json (set maven) through //app:both";
    let cases = [
        Case {
            calls: 0,
            lines: &[],
            note: None,
            scopes: &["//..."],
            selected: &["maven", "zig_pkgs"],
        },
        Case {
            calls: 0,
            lines: &[],
            note: None,
            scopes: &["maven"],
            selected: &["maven"],
        },
        Case {
            calls: 2,
            lines: &[uses],
            note: Some(&selected),
            scopes: &["//app:both"],
            selected: &["maven"],
        },
        Case {
            calls: 2,
            lines: &[],
            note: Some(&unselected),
            scopes: &["//app:both"],
            selected: &[],
        },
        Case {
            calls: 2,
            lines: &["//app:none uses no lock file of a dependency set"],
            note: None,
            scopes: &["//app:none"],
            selected: &["zig_pkgs"],
        },
        Case {
            calls: 2,
            lines: &[],
            note: Some(gone),
            scopes: &["//app:gone"],
            selected: &["maven"],
        },
        Case {
            calls: 2,
            lines: &[],
            note: None,
            scopes: &["//:maven_install.json"],
            selected: &["maven"],
        },
        Case {
            calls: 2,
            lines: &[],
            note: Some(&gone_and_unselected),
            scopes: &["//app:both", "//app:gone"],
            selected: &[],
        },
    ];
    for case in cases {
        let bazel = Bazel {
            calls: Cell::new(0),
            code: 3,
        };
        let run_sets: Vec<ResolvedSet> = registry
            .sets
            .iter()
            .filter(|set| case.selected.contains(&set.name.as_str()))
            .map(ResolvedSet::of)
            .collect();
        let mut unchecked = Unchecked::default();
        let lines = name_lock_files(
            workspace.path(),
            &bazel,
            &[],
            &registry,
            &run_sets,
            &strings(case.scopes),
            &mut unchecked,
        )
        .expect("the graph is readable");
        assert_eq!(lines, case.lines, "{:?}", case.scopes);
        assert_eq!(unchecked.note().as_deref(), case.note, "{:?}", case.scopes);
        assert_eq!(bazel.calls.get(), case.calls, "{:?}", case.scopes);
    }
}

#[test]
fn a_graph_that_cannot_be_read_fails_the_scope() {
    let workspace = tempdir("audit-lock-files-");
    write_file(workspace.path(), "MODULE.bazel", MODULE);
    let registry = discover(MODULE, &|_: &str| Err(io::ErrorKind::NotFound.into()))
        .expect("module loads")
        .expect("sets");
    let bazel = Bazel {
        calls: Cell::new(0),
        code: 7,
    };
    let result = name_lock_files(
        workspace.path(),
        &bazel,
        &[],
        &registry,
        &[],
        &strings(&["//app:both"]),
        &mut Unchecked::default(),
    );
    assert!(
        matches!(
            result,
            Err(LockFilesError::Graph(UsedRepositoriesError::Query(_)))
        ),
        "{result:?}"
    );
}
