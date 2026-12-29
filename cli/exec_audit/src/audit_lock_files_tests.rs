use super::*;
use core::cell::Cell;
use dx_adopt::dependency_sets::discover;
use dx_error::code::ErrorCode;
use dx_plan::resolve::QueryResult;
use dx_test_scratch::{tempdir, write_file};
use dx_testing::cli::{graph_rule, graph_stdout, strings};
use std::io;

const MODULE: &str = r#"bazel_dep(name = "rules_jvm_external", version = "7.0")
maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.from_toml(name = "maven", libs_versions_toml = "//:gradle/libs.versions.toml")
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
            graph_rule("//:plain", &[], &[]),
        ]);
        Ok(QueryResult {
            code: Some(self.code),
            stderr: b"ERROR: Evaluation of query \"x\" failed: errors were encountered while computing transitive closure\n".to_vec(),
            stdout: stdout.into_bytes(),
        })
    }
}

struct Case<'case> {
    lines: &'case [&'case str],
    note: Option<&'case str>,
    scopes: &'case [&'case str],
}

const GAPS: &str = "no dependency set: @loose (used by //app:both); sets the scope may use (MODULE.bazel has no use_repo for them): zig_pkgs; repositories Bazel has not downloaded: @@tool+mac (used by @tool//:all)";

fn choose<'registry>(
    registry: &'registry Registry,
    code: i32,
    scopes: &[&str],
) -> Result<LockScope<'registry>, Failure> {
    let workspace = tempdir("audit-lock-files-");
    write_file(workspace.path(), "MODULE.bazel", MODULE);
    let bazel = Bazel {
        calls: Cell::new(0),
        code,
    };
    let chosen = choose_lock_files(
        Command::License,
        &SourceTree::changing(workspace.path()),
        &bazel,
        &[],
        registry,
        &strings(scopes),
        false,
    );
    let is_argument_error = chosen
        .as_ref()
        .is_err_and(|failure| failure.code == ErrorCode::InvalidArguments);
    assert!(
        !is_argument_error || bazel.calls.get() == 0,
        "a refused scope asks Bazel nothing"
    );
    chosen
}

fn sets() -> Registry {
    discover(MODULE, &|_: &str| Err(ErrorKind::NotFound.into()))
        .expect("module loads")
        .expect("sets")
}

#[test]
fn a_target_scope_names_its_lock_files_and_every_gap() {
    let registry = sets();
    let gaps = format!("not checked: {GAPS}");
    let beside = format!(
        "not checked: targets that use no lock file of a dependency set: //app:none; {GAPS}"
    );
    let gone = format!("not checked: scopes that match no target: //app:gone; {GAPS}");
    let uses = "//app:both uses maven_install.json (set maven) through //app:both";
    let cases = [
        Case {
            lines: &[],
            note: None,
            scopes: &["//..."],
        },
        Case {
            lines: &[uses],
            note: Some(&gaps),
            scopes: &["//app:both"],
        },
        Case {
            lines: &[uses],
            note: Some(&gone),
            scopes: &["//app:both", "//app:gone"],
        },
        Case {
            lines: &[
                "//app:both //app:none uses maven_install.json (set maven) through //app:both",
            ],
            note: Some(&beside),
            scopes: &["//app:both", "//app:none"],
        },
        Case {
            lines: &[],
            note: Some(
                "not checked: targets that use no lock file of a dependency set: //app:none; sets the scope may use (MODULE.bazel has no use_repo for them): zig_pkgs",
            ),
            scopes: &["//app:none"],
        },
        Case {
            lines: &[],
            note: Some(
                "not checked: targets that use no lock file of a dependency set: //:all; dependency sets in the scope that none of its targets use (add the set name as a scope): maven_install.json (set maven); sets the scope may use (MODULE.bazel has no use_repo for them): zig_pkgs",
            ),
            scopes: &["//:all"],
        },
    ];
    for case in cases {
        let chosen = choose(&registry, 3, case.scopes).expect("the graph is readable");
        let mut unchecked = Unchecked::default();
        note_gaps(&chosen, &mut unchecked);
        assert_eq!(lock_lines(&chosen), case.lines, "{:?}", case.scopes);
        assert_eq!(unchecked.note().as_deref(), case.note, "{:?}", case.scopes);
    }
}

#[test]
fn a_scope_without_an_answer_is_refused() {
    let registry = sets();
    let none = Registry { sets: Vec::new() };
    let hint = no_dependency_sets("rules_dx");
    let cases = [
        (
            &registry,
            "maven:x:y",
            ErrorCode::InvalidArguments,
            "dx license checks whole dependency sets: pass maven, not maven:x:y",
        ),
        (
            &registry,
            "//app:both",
            ErrorCode::QueryFailed,
            "cannot tell which lock files",
        ),
        (&none, "crates", ErrorCode::InvalidArguments, &hint),
        (&none, "MODULE.bazel", ErrorCode::InvalidArguments, &hint),
    ];
    for scope in [
        "MODULE.bazel.lock",
        "./MODULE.bazel.lock",
        "//:MODULE.bazel.lock",
    ] {
        let chosen = choose(&registry, 7, &[scope]).expect(scope);
        assert!(
            chosen.selected.is_empty() && chosen.targets.is_empty(),
            "{scope}"
        );
    }
    for (known, scope, code, message) in cases {
        let failure = choose(known, 7, &[scope]).expect_err(scope);
        assert_eq!(failure.code, code, "{failure:?}");
        assert!(failure.message.contains(message), "{failure:?}");
    }
}

const MODULES_LOCK: &str =
    r#"{"registryFileHashes":{"https://bcr.bazel.build/modules/zlib/1.3.1/source.json":"00"}}"#;

const DEPENDS: &str = "module(name = \"app\")\nbazel_dep(name = \"zlib\", version = \"1.3.1\")\n";

fn module_set_of(
    module: &str,
    lock: Option<&str>,
    command: Command,
    scopes: &[&str],
) -> Result<Option<String>, &'static str> {
    let workspace = dx_test_scratch::scratch("audit-module-set").expect("scratch");
    write_file(workspace.path(), "MODULE.bazel", module);
    if let Some(lock) = lock {
        write_file(workspace.path(), "MODULE.bazel.lock", lock);
    }
    let registry = Registry { sets: Vec::new() };
    module_set(command, workspace.path(), &registry, &strings(scopes))
        .map(|found| found.map(|set| set.name))
}

#[test]
fn audits_of_the_whole_workspace_check_locked_bazel_modules() {
    let bazel = Ok(Some("bazel".to_owned()));
    let unasked = Ok(None);
    let unregistered = Err("MODULE.bazel.lock lists no registry files");
    let unlocked = Err("no MODULE.bazel.lock");
    for (lock, command, scopes, expected) in [
        (Some(MODULES_LOCK), Command::Security, "//...", &bazel),
        (
            Some(MODULES_LOCK),
            Command::Security,
            "MODULE.bazel",
            &bazel,
        ),
        (Some(MODULES_LOCK), Command::Security, "//app/...", &unasked),
        (Some(MODULES_LOCK), Command::License, "//...", &bazel),
        (Some(MODULES_LOCK), Command::License, "...", &bazel),
        (Some(MODULES_LOCK), Command::License, "./...", &bazel),
        (
            Some(MODULES_LOCK),
            Command::License,
            "./MODULE.bazel",
            &bazel,
        ),
        (
            Some(MODULES_LOCK),
            Command::License,
            "//:MODULE.bazel",
            &bazel,
        ),
        (
            Some(MODULES_LOCK),
            Command::Security,
            "./MODULE.bazel.lock",
            &bazel,
        ),
        (Some(MODULES_LOCK), Command::License, "//app/...", &unasked),
        (
            Some(r#"{"registryFileHashes":{}}"#),
            Command::Security,
            "//...",
            &unregistered,
        ),
        (None, Command::Security, "//...", &unlocked),
        (None, Command::Security, "//app/...", &unasked),
        (Some("not a lock"), Command::Security, "//...", &bazel),
    ] {
        assert_eq!(
            &module_set_of(DEPENDS, lock, command, &[scopes]),
            expected,
            "{lock:?} {scopes}"
        );
    }
    assert_eq!(
        module_set_of(
            "module(name = \"app\")\n",
            None,
            Command::Security,
            &["//..."]
        ),
        unasked,
        "without a bazel_dep there is no module to leave unchecked"
    );
}
