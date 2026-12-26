use super::*;
use crate::failure::Failure;
use core::cell::RefCell;
use dx_adopt::dependency_sets::{discover, split_selectors};
use dx_error::code::ErrorCode;
use dx_plan::resolve::{QueryFailure, QueryResult};
use dx_test_scratch::{TempDir, tempdir, write_file};
use dx_testing::cli::{graph_rule, graph_stdout, strings};
use std::io;
use std::path::Path;

const MODULE: &str = r#"bazel_dep(name = "rules_jvm_external", version = "7.0")
maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.install(name = "maven", lock_file = "//:maven_install.json")
maven.install(name = "idle", lock_file = "//tools:idle_install.json")
maven.install(name = "nested", lock_file = "//apps/old:nested_install.json")
maven.install(name = "skipped", lock_file = "//old:skipped_install.json")
use_repo(maven, "idle", "maven", "nested", "skipped")
zig = use_extension("@rules_dx//zig:extensions.bzl", "zig")
zig.lock(name = "zig_pkgs", lock = "//zig:zig.lock.json")
"#;

const MAPPING: &str = r#"{"idle": "rules_jvm_external++maven+idle", "maven": "rules_jvm_external++maven+maven", "nested": "rules_jvm_external++maven+nested", "skipped": "rules_jvm_external++maven+skipped"}"#;

struct Bazel {
    code: i32,
    mapping: &'static str,
    seen: RefCell<Vec<Vec<String>>>,
    stderr: &'static str,
}

impl Bazel {
    const fn answering(code: i32, stderr: &'static str) -> Self {
        Self {
            code,
            mapping: MAPPING,
            seen: RefCell::new(Vec::new()),
            stderr,
        }
    }
}

impl QueryRunner for Bazel {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.seen.borrow_mut().push(argv.to_vec());
        if argv.iter().any(|arg| arg == "dump_repo_mapping") {
            return Ok(QueryResult {
                code: Some(0),
                stderr: Vec::new(),
                stdout: self.mapping.as_bytes().to_vec(),
            });
        }
        let stdout = graph_stdout(&[
            graph_rule(
                "//apps/web:web",
                &["//apps/web:web.kt", "@maven//:guava"],
                &[],
            ),
            graph_rule("//docs:docs", &[], &[]),
            graph_rule("//old:app", &["@maven//:guava"], &[]),
            graph_rule("//tools:gen", &["@maven//:guava"], &[]),
        ]);
        Ok(QueryResult {
            code: Some(self.code),
            stderr: self.stderr.as_bytes().to_vec(),
            stdout: stdout.into_bytes(),
        })
    }
}

struct Repo {
    registry: Registry,
    workspace: TempDir,
}

impl Repo {
    fn new() -> Self {
        let workspace = tempdir("dx-lock-scope-");
        for (path, text) in [
            ("MODULE.bazel", MODULE),
            ("BUILD.bazel", ""),
            ("apps/old/BUILD.bazel", "# dx:exclude\n"),
            ("apps/web/BUILD.bazel", ""),
            ("apps/web/web.kt", ""),
            ("apps/web/loose.kt", ""),
            ("docs/BUILD.bazel", ""),
            ("old/BUILD.bazel", "# dx:exclude\n"),
            ("old/app.kt", ""),
            ("tools/BUILD.bazel", ""),
        ] {
            write_file(workspace.path(), path, text);
        }
        let registry = discover(MODULE, &|_: &str| Err(io::ErrorKind::NotFound.into()))
            .expect("module loads")
            .expect("sets");
        Self {
            registry,
            workspace,
        }
    }

    fn choose(&self, bazel: &Bazel, scopes: &[&str]) -> Result<LockScope<'_>, LockScopeError> {
        lock_scope(
            &SourceTree::changing(self.workspace.path()),
            bazel,
            &[],
            &self.registry,
            split_selectors(&self.registry, &strings(scopes)).expect("selectors"),
        )
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Seen<'case> {
    empty: &'case [&'case str],
    excluded: &'case [&'case str],
    lockless: &'case [&'case str],
    queries: usize,
    sets: &'case [&'case str],
    targets: &'case [&'case str],
    unused: &'case [&'case str],
}

const EVERY_SET: &[&str] = &["idle", "maven", "nested", "skipped", "zig_pkgs"];

#[test]
fn scopes_choose_the_sets_their_targets_use() {
    let repo = Repo::new();
    let whole = || Seen {
        sets: EVERY_SET,
        targets: &["//..."],
        ..Seen::default()
    };
    let named = |sets| Seen {
        sets,
        ..Seen::default()
    };
    let web = |queries| Seen {
        queries,
        sets: &["maven"],
        targets: &["//apps/web:web"],
        ..Seen::default()
    };
    let cases: [(&[&str], Seen<'_>); 21] = [
        (&["//..."], whole()),
        (&["."], whole()),
        (&["//...", "docs"], whole()),
        (
            &["//...", "old"],
            Seen {
                targets: &["//...", "//old/..."],
                ..whole()
            },
        ),
        (
            &["apps"],
            Seen {
                excluded: &["//apps/old/..."],
                sets: &["maven", "nested"],
                targets: &["//apps/..."],
                ..web(2)
            },
        ),
        (
            &["apps", "apps/old"],
            Seen {
                empty: &["//apps/old/..."],
                sets: &["maven", "nested"],
                targets: &["//apps/..."],
                ..web(2)
            },
        ),
        (
            &["old", "apps/web"],
            Seen {
                sets: &["maven", "skipped"],
                targets: &["//apps/web/...", "//old/..."],
                ..web(2)
            },
        ),
        (
            &["//docs", "//apps/web:web"],
            Seen {
                lockless: &["//docs"],
                targets: &["//docs", "//apps/web:web"],
                ..web(2)
            },
        ),
        (&["MODULE.bazel"], named(EVERY_SET)),
        (&["idle"], named(&["idle"])),
        (&["tools/idle_install.json"], named(&["idle"])),
        (&["//tools:idle_install.json"], named(&["idle"])),
        (
            &["maven", "//zig:zig.lock.json"],
            named(&["maven", "zig_pkgs"]),
        ),
        (&["//apps/web:web"], web(2)),
        (&["apps/web/web.kt"], web(3)),
        (
            &["apps/web"],
            Seen {
                targets: &["//apps/web/..."],
                ..web(2)
            },
        ),
        (
            &["tools"],
            Seen {
                queries: 2,
                sets: &["maven"],
                targets: &["//tools/..."],
                unused: &["idle"],
                ..Seen::default()
            },
        ),
        (
            &["idle", "tools/..."],
            Seen {
                queries: 2,
                sets: &["idle", "maven"],
                targets: &["//tools/..."],
                ..Seen::default()
            },
        ),
        (
            &["//docs"],
            Seen {
                lockless: &["//docs"],
                queries: 2,
                targets: &["//docs"],
                ..Seen::default()
            },
        ),
        (
            &["//gone:gone", "//docs"],
            Seen {
                empty: &["//gone:gone"],
                lockless: &["//docs"],
                queries: 2,
                targets: &["//docs"],
                ..Seen::default()
            },
        ),
        (
            &["//gone:gone", "maven"],
            Seen {
                empty: &["//gone:gone"],
                queries: 2,
                sets: &["maven"],
                ..Seen::default()
            },
        ),
    ];
    for (scopes, expected) in cases {
        let bazel = Bazel::answering(0, "");
        let found = repo.choose(&bazel, scopes).expect("the graph is readable");
        let sets: Vec<&str> = found
            .selected
            .iter()
            .map(|target| target.set.name.as_str())
            .collect();
        let unused: Vec<&str> = found.unused.iter().map(|set| set.name.as_str()).collect();
        assert_eq!(sets, expected.sets, "{scopes:?}");
        assert_eq!(unused, expected.unused, "{scopes:?}");
        assert_eq!(found.empty_scopes, expected.empty, "{scopes:?}");
        assert_eq!(found.excluded, expected.excluded, "{scopes:?}");
        assert_eq!(found.lockless, expected.lockless, "{scopes:?}");
        assert_eq!(found.targets, expected.targets, "{scopes:?}");
        let calls = bazel.seen.borrow();
        assert_eq!(calls.len(), expected.queries, "{scopes:?}: {calls:?}");
    }
}

#[test]
fn a_scope_that_cannot_be_answered_is_a_failure_with_a_next_step() {
    let repo = Repo::new();
    let blocked = "ERROR: /w/apps/web/BUILD.bazel:1:1: error loading package 'apps/web': at /w/x.bzl:1:1: no such package '@@rules_x+//': download is disabled\n";
    let sets = "; use //... for the whole repository, or name a dependency set: idle, maven, nested, skipped, zig_pkgs";
    let cases = [
        ("//gone:gone", 0, "", ErrorCode::InvalidScope, sets, None),
        ("gone", 0, "", ErrorCode::InvalidScope, sets, None),
        ("apps/web/loose.kt", 0, "", ErrorCode::NoOwner, sets, None),
        (
            "apps/web",
            3,
            blocked,
            ErrorCode::QueryFailed,
            "@@rules_x+",
            Some("run `dx fetch apps/web`, then try again"),
        ),
        (
            "apps/web/web.kt",
            3,
            blocked,
            ErrorCode::QueryFailed,
            "@@rules_x+",
            Some("run `dx fetch //...`, then try again"),
        ),
    ];
    for (scope, code, stderr, expected, named, next) in cases {
        let error = repo
            .choose(&Bazel::answering(code, stderr), &[scope])
            .expect_err(scope);
        let failure = Failure::lock_scope(&error);
        assert_eq!(failure.code, expected, "{error}");
        assert_eq!(failure.next.as_deref(), next, "{error}");
        assert_eq!(failure.exit, 2, "{error}");
        assert!(failure.message.contains(named), "{error}");
    }
}

const OLD_NEEDS_A_DOWNLOAD: &str = "ERROR: /w/old/BUILD.bazel:1:1: error loading package 'old': at /w/x.bzl:1:1: no such package '@@rules_x+//': download is disabled\n";

#[test]
fn an_excluded_folder_that_does_not_load_is_named_and_blocks_no_other_file() {
    let repo = Repo::new();
    for stderr in [
        OLD_NEEDS_A_DOWNLOAD,
        "ERROR: /w/old/BUILD.bazel:2:1: syntax error at 'x': expected )\nERROR: package contains errors: old\n",
    ] {
        let found = repo
            .choose(&Bazel::answering(3, stderr), &["apps/web/web.kt"])
            .unwrap_or_else(|error| panic!("{stderr}: {error}"));
        let sets: Vec<&str> = found
            .selected
            .iter()
            .map(|target| target.set.name.as_str())
            .collect();
        assert_eq!(sets, ["maven"], "{stderr}");
        assert_eq!(found.targets, ["//apps/web:web"], "{stderr}");
        assert_eq!(found.excluded, ["//old/..."], "{stderr}");
    }
}

#[test]
fn a_file_that_needs_an_excluded_folder_names_the_folder_to_fetch() {
    let repo = Repo::new();
    for scope in ["old/app.kt", "apps/web/loose.kt"] {
        let error = repo
            .choose(&Bazel::answering(3, OLD_NEEDS_A_DOWNLOAD), &[scope])
            .expect_err(scope);
        let failure = Failure::lock_scope(&error);
        assert_eq!(failure.code, ErrorCode::QueryFailed, "{error}");
        assert_eq!(
            failure.next.as_deref(),
            Some("run `dx fetch //... //old/...`, then try again"),
            "{error}"
        );
    }
}

#[test]
fn an_unreadable_mapping_keeps_the_reason_and_names_no_next_step() {
    let repo = Repo::new();
    let bazel = Bazel {
        mapping: "boom",
        ..Bazel::answering(0, "")
    };
    let error = repo
        .choose(&bazel, &["//docs"])
        .expect_err("the mapping is not JSON");
    let LockScopeError::Locks { error: cause, .. } = &error else {
        panic!("{error:?}");
    };
    assert!(
        matches!(
            cause.as_ref(),
            LockFilesError::Mapping(ResolveError::QueryFailed {
                failure: QueryFailure::Output { .. },
                ..
            })
        ),
        "{cause:?}"
    );
    let failure = Failure::lock_scope(&error);
    assert_eq!(failure.code, ErrorCode::QueryFailed, "{error}");
    assert_eq!(failure.next, None, "{error}");
    assert_eq!(failure.exit, 1, "{error}");
    assert!(failure.message.contains(&cause.to_string()), "{error}");
}

#[test]
fn an_unreadable_graph_is_never_an_answer() {
    let repo = Repo::new();
    for scopes in [&["//docs"][..], &["apps/web/web.kt"], &["maven", "docs"]] {
        let error = repo
            .choose(&Bazel::answering(7, "ERROR: boom\n"), scopes)
            .expect_err("the query failed");
        let LockScopeError::Locks { error: cause, .. } = &error else {
            panic!("{error:?}");
        };
        let LockFilesError::Graph(UsedRepositoriesError::Query(failure)) = cause.as_ref() else {
            panic!("{cause:?}");
        };
        assert!(
            matches!(
                failure,
                ResolveError::QueryFailed {
                    failure: QueryFailure::Exit { .. },
                    ..
                }
            ),
            "{failure:?}"
        );
        assert_ne!(Failure::lock_scope(&error).exit, 0, "{error}");
    }
}

#[test]
fn a_set_whose_manifest_is_in_the_scope_is_named_when_nothing_uses_it() {
    let workspace = tempdir("dx-lock-scope-manifest-");
    for (path, text) in [
        ("MODULE.bazel", MODULE),
        ("docs/BUILD.bazel", ""),
        ("apps/web/BUILD.bazel", ""),
    ] {
        write_file(workspace.path(), path, text);
    }
    let mut registry = discover(MODULE, &|_: &str| Err(io::ErrorKind::NotFound.into()))
        .expect("module loads")
        .expect("sets");
    for set in &mut registry.sets {
        if set.name == "idle" {
            set.manifests = strings(&["docs/pom.json"]);
        }
    }
    for (scope, expected) in [("docs", &["idle"][..]), ("apps/web", &[])] {
        let bazel = Bazel::answering(0, "");
        let found = lock_scope(
            &SourceTree::changing(workspace.path()),
            &bazel,
            &[],
            &registry,
            split_selectors(&registry, &strings(&[scope])).expect("selectors"),
        )
        .expect("the graph is readable");
        let unused: Vec<&str> = found.unused.iter().map(|set| set.name.as_str()).collect();
        assert_eq!(unused, expected, "{scope}");
    }
}
