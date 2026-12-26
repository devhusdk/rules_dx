use alloc::collections::{BTreeMap, BTreeSet};
use dx_adopt::SourceTree;
use dx_exec_core::common::read_output_events;
use dx_lcov::SOURCES_ASPECT;
use dx_output::OutputMode;
use dx_plan::args::Command;
use dx_plan::resolve::{QueryResult, QueryRunner, ResolvedScope, ScopedSources};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

struct NoQueries;

impl QueryRunner for NoQueries {
    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.run_query(argv, cwd)
    }

    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Err(io::Error::other("no query expected"))
    }
}

fn labels(targets: &[&str]) -> ResolvedScope {
    let owned_targets: Vec<String> = targets.iter().map(|target| (*target).to_owned()).collect();
    ResolvedScope {
        scope: dx_process::Scope::Labels(owned_targets.clone()),
        targets: owned_targets,
        excluded: Vec::new(),
        kept: Vec::new(),
    }
}

fn member(command: Command, aspects: &[&str], resolved: ResolvedScope) -> super::Member {
    super::Member {
        checks: BTreeMap::new(),
        command,
        aspects: aspects.iter().map(|name| (*name).to_owned()).collect(),
        resolved,
    }
}

fn shared_build(
    scopes: [ResolvedScope; 2],
    failing: Option<&[(Option<&str>, Option<&str>)]>,
) -> super::SharedBuild {
    let [format, lint] = scopes;
    super::SharedBuild {
        bep: Rc::new(super::EventFile(PathBuf::new())),
        events: None,
        members: vec![
            member(Command::Format, &["q:f.bzl%format", "q:f.bzl%both"], format),
            member(Command::Lint, &["q:f.bzl%lint", "q:f.bzl%both"], lint),
        ],
        bazel_options: Vec::new(),
        code: 1,
        failing: failing.map(|failing| {
            failing
                .iter()
                .map(|(label, aspect)| (label.map(str::to_owned), aspect.map(str::to_owned)))
                .collect()
        }),
        failures: None,
        stopped: false,
        unbuilt_tests: BTreeSet::new(),
        unread: 2,
    }
}

fn failed_build(failing: Option<&[Option<&str>]>) -> super::SharedBuild {
    let aspects: Option<Vec<(Option<&str>, Option<&str>)>> = failing.map(|failing| {
        failing
            .iter()
            .map(|aspect| (Some("//a:x"), *aspect))
            .collect()
    });
    shared_build([labels(&["//..."]), labels(&["//..."])], aspects.as_deref())
}

#[test]
fn a_failure_goes_to_every_phase_that_passed_its_aspect() {
    let codes = |failing: Option<&[Option<&str>]>| {
        let build = failed_build(failing);
        (
            build.phase_code(Command::Format),
            build.phase_code(Command::Lint),
        )
    };
    assert_eq!(codes(Some(&[Some("q:f.bzl%lint")])), (0i32, 1i32));
    assert_eq!(codes(Some(&[Some("q:f.bzl%format")])), (1i32, 0i32));
    assert_eq!(
        codes(Some(&[Some("q:f.bzl%both")])),
        (1i32, 1i32),
        "shared aspect"
    );
    assert_eq!(
        codes(Some(&[Some("q:f.bzl%lint"), Some("q:f.bzl%format")])),
        (1i32, 1i32),
        "a foreign failure masks no own failure"
    );
    assert_eq!(codes(Some(&[None])), (1i32, 1i32), "target-level failure");
    assert_eq!(
        codes(Some(&[Some("q:f.bzl%other")])),
        (1i32, 1i32),
        "unknown aspect"
    );
    assert_eq!(codes(None), (1i32, 1i32), "unreadable events");
}

#[test]
fn a_test_that_does_not_build_fails_no_quality_phase() {
    let codes = |aspect: Option<&str>| {
        let mut build = failed_build(Some(&[aspect]));
        build.unbuilt_tests = ["//a:x".to_owned()].into();
        (
            build.phase_code(Command::Format),
            build.phase_code(Command::Lint),
        )
    };
    assert_eq!(codes(None), (0i32, 0i32));
    assert_eq!(codes(Some("q:f.bzl%lint")), (0i32, 1i32));
}

#[test]
fn a_joined_build_passes_the_test_phase_only_what_its_tests_did() {
    let scratch = dx_test_scratch::tempdir("dx-joined-tests-");
    let bep = scratch.path().join("events.bin");
    let summary =
        |body: &str| format!(r#"{{"id": {{"testSummary": {{"label": "//a:t"}}}}, {body}}}"#);
    let passed = summary(r#""testSummary": {"overallStatus": "PASSED"}"#);
    let failed = summary(r#""testSummary": {"overallStatus": "FAILED"}"#);
    let aborted = summary(r#""aborted": {"reason": "USER_INTERRUPTED"}"#);
    let tests_code = |code: i32, failing: Option<&[Option<&str>]>, summaries: &[&String]| {
        let lines: Vec<&str> = summaries.iter().map(|line| line.as_str()).collect();
        std::fs::write(
            &bep,
            dx_bep_testing::encode_stream(&lines.join("\n")).expect("encode"),
        )
        .expect("bep");
        let mut build = failed_build(failing);
        build.code = code;
        build.events = Some(Rc::new(read_output_events(&bep).expect("events")));
        build.tests_code()
    };
    let lint = Some(&[Some("q:f.bzl%lint")][..]);
    for own in [0i32, 3, 4] {
        assert_eq!(
            tests_code(own, Some(&[]), &[&passed]),
            own,
            "Bazel's own answer"
        );
    }
    assert_eq!(tests_code(1, lint, &[&passed]), 0i32, "only lint failed");
    assert_eq!(
        tests_code(1, lint, &[&passed, &failed]),
        3i32,
        "lint and a test"
    );
    assert_eq!(tests_code(1, lint, &[]), 4i32, "no test ran");
    assert_eq!(
        tests_code(1, lint, &[&passed, &aborted]),
        1i32,
        "a test without a result"
    );
    assert_eq!(
        tests_code(1, Some(&[Some("q:f.bzl%lint"), None]), &[&failed]),
        1i32,
        "a target that does not build"
    );
    assert_eq!(tests_code(1, None, &[&passed]), 1i32, "unreadable events");
}

#[test]
fn a_failure_goes_only_to_the_phases_that_own_its_target() {
    let codes = |failing: &[(Option<&str>, Option<&str>)]| {
        let build = shared_build(
            [labels(&["//a:f"]), labels(&["//a:f", "//a:l"])],
            Some(failing),
        );
        (
            build.phase_code(Command::Format),
            build.phase_code(Command::Lint),
        )
    };
    assert_eq!(
        codes(&[(Some("//a:l"), Some("q:f.bzl%format"))]),
        (0i32, 0i32)
    );
    assert_eq!(
        codes(&[(Some("//a:l"), Some("q:f.bzl%both"))]),
        (0i32, 1i32)
    );
    assert_eq!(
        codes(&[(Some("@@//a:l"), None)]),
        (0i32, 1i32),
        "target-level"
    );
    assert_eq!(
        codes(&[(Some("//a:f"), None)]),
        (1i32, 1i32),
        "shared target"
    );
    assert_eq!(
        codes(&[(Some("//a:f"), Some("q:f.bzl%lint"))]),
        (0i32, 1i32)
    );
    assert_eq!(
        codes(&[(None, Some("q:f.bzl%format"))]),
        (1i32, 0i32),
        "no label"
    );
    assert_eq!(
        codes(&[(Some("//other:t"), None)]),
        (1i32, 1i32),
        "unlisted label"
    );
}

#[test]
fn each_phase_leaves_out_the_targets_only_other_phases_selected() {
    let build = shared_build(
        [labels(&["//a:f", "//a:g"]), labels(&["//a:f", "//a:l"])],
        None,
    );
    let format = build.foreign(Command::Format);
    assert_eq!(format.labels, ["//a:l".to_owned()].into());
    assert_eq!(
        format.aspects,
        [SOURCES_ASPECT.to_owned(), "q:f.bzl%lint".to_owned()].into()
    );
    let lint = build.foreign(Command::Lint);
    assert_eq!(lint.labels, ["//a:g".to_owned()].into());
    let same = shared_build([labels(&["//..."]), labels(&["//..."])], None);
    assert!(same.foreign(Command::Format).labels.is_empty());
}

fn build_with_checks(failing: Option<&[(Option<&str>, Option<&str>)]>) -> super::SharedBuild {
    let mut build = shared_build([labels(&["//..."]), labels(&["//..."])], failing);
    for (member, check) in build.members.iter_mut().zip(["//a:x.format", "//a:x.lint"]) {
        member.checks = BTreeMap::from([(check.to_owned(), "//a:x".to_owned())]);
    }
    build
}

#[test]
fn each_phase_sees_its_own_checks_under_their_owner_and_no_other() {
    let lint = build_with_checks(None).foreign(Command::Lint);
    assert_eq!(lint.labels, ["//a:x.format".to_owned()].into());
    assert_eq!(lint.owner_of("@@//a:x.lint"), "//a:x");
    assert_eq!(lint.owner_of("//a:y"), "//a:y");
}

#[test]
fn a_failed_check_target_fails_only_its_own_phase() {
    let mut build = build_with_checks(Some(&[(Some("@@//a:x.lint"), None)]));
    assert_eq!(build.phase_code(Command::Format), 0i32);
    assert_eq!(build.phase_code(Command::Lint), 1i32);
    let scratch = dx_test_scratch::tempdir("dx-joined-checks-");
    let bep = scratch.path().join("events.bin");
    let passed = r#"{"id": {"testSummary": {"label": "//a:t"}}, "testSummary": {"overallStatus": "PASSED"}}"#;
    std::fs::write(&bep, dx_bep_testing::encode_stream(passed).expect("encode")).expect("bep");
    build.events = Some(Rc::new(read_output_events(&bep).expect("events")));
    assert_eq!(build.tests_code(), 0i32);
}

#[test]
fn target_lists_share_a_build_and_patterns_only_an_identical_one() {
    let format = labels(&["//a:f"]);
    let lint = labels(&["//a:f", "//b:l"]);
    let everything = labels(&["//..."]);
    assert!(super::shares_build(&lint, &format));
    assert!(super::shares_build(&everything, &everything));
    assert!(!super::shares_build(&everything, &format));
    assert!(!super::shares_build(&labels(&["//b:all"]), &format));
    let union = super::union_scope(&[(Command::Format, format), (Command::Lint, lint.clone())])
        .expect("union");
    assert_eq!(union.targets, lint.targets);
    let same = super::union_scope(&[
        (Command::Format, everything.clone()),
        (Command::Lint, everything.clone()),
    ]);
    assert_eq!(same, Some(everything));
}

#[test]
fn each_unread_file_is_named_in_one_warning() {
    let unread = |paths: &[&str]| -> BTreeMap<String, String> {
        paths
            .iter()
            .map(|path| ((*path).to_owned(), "permission denied".to_owned()))
            .collect()
    };
    for (output, notices) in [
        (OutputMode::Json, vec!["a.yaml", "b.yaml"]),
        (OutputMode::Text { quiet: true }, vec![]),
    ] {
        let mut notified = super::Notified::default();
        let mut out = Vec::new();
        let mut err = Vec::new();
        for paths in [&["a.yaml"][..], &["a.yaml", "b.yaml"]] {
            notified
                .warn_unread(output, &mut out, &mut err, &unread(paths))
                .expect("written");
        }
        let err = String::from_utf8(err).expect("stderr");
        let warned: Vec<(&str, bool)> = dx_testing::cli::stderr_diagnostics(&err)
            .into_iter()
            .map(|(code, message)| (code, message.contains("permission denied")))
            .collect();
        assert_eq!(warned, [("unreadable_file", true); 2], "{err}");
        let events = dx_testing::cli::json_events(&String::from_utf8(out).expect("stdout"));
        let named: Vec<&str> = events
            .iter()
            .filter(|event| event["severity"] == "warning" && event["code"] == "unreadable_file")
            .filter_map(|event| event["path"].as_str())
            .collect();
        assert_eq!(named, notices, "{events:?}");
    }
}

fn memo_workspace() -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir("dx-scope-memo-");
    dx_test_scratch::write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
    dx_test_scratch::write(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
    dx_test_scratch::write(scratch.path(), "pkg/a.rs", "").unwrap();
    scratch
}

#[test]
fn a_memo_resolves_a_scope_once() {
    let scratch = memo_workspace();
    let root = scratch.path();
    let targets = vec!["//pkg:a".to_owned()];
    let mut memo = super::ScopeMemo::default();
    let first = memo
        .resolve(&targets, &[], &SourceTree::changing(root), &NoQueries)
        .expect("first");
    dx_test_scratch::write(root, "pkg/BUILD.bazel", "# dx:exclude\n").unwrap();
    assert_eq!(
        memo.resolve(&targets, &[], &SourceTree::changing(root), &NoQueries)
            .expect("again"),
        first
    );
    let fresh = super::ScopeMemo::default()
        .resolve(&targets, &[], &SourceTree::changing(root), &NoQueries)
        .expect("fresh");
    assert_ne!(fresh, first);
}

#[test]
fn a_memo_computes_the_marks_of_a_scope_once() {
    let scratch = memo_workspace();
    let root = scratch.path();
    let targets = vec!["//...".to_owned()];
    let mut memo = super::ScopeMemo::default();
    let first = memo
        .marks(
            &targets,
            &[],
            &SourceTree::changing(root),
            &RuleQueries::answering(0),
        )
        .expect("first");
    dx_test_scratch::write(root, "pkg/b.go", "").unwrap();
    assert_eq!(
        memo.marks(&targets, &[], &SourceTree::changing(root), &NoQueries)
            .expect("again"),
        first
    );
    let fresh = super::ScopeMemo::default()
        .marks(
            &targets,
            &[],
            &SourceTree::changing(root),
            &RuleQueries::answering(0),
        )
        .expect("fresh");
    assert_ne!(fresh, first);
}

struct RuleQueries {
    code: i32,
    expressions: core::cell::RefCell<Vec<String>>,
}

impl RuleQueries {
    fn answering(code: i32) -> Self {
        Self {
            code,
            expressions: core::cell::RefCell::new(Vec::new()),
        }
    }
}

impl QueryRunner for RuleQueries {
    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.run_query(argv, cwd)
    }

    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        let file = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--query_file="))
            .ok_or_else(|| io::Error::other("no query file"))?;
        let expression = std::fs::read_to_string(file)?;
        let labels: Vec<&str> = expression.split('"').skip(1).step_by(2).collect();
        let stdout = if expression.starts_with("set(") {
            labels
                .iter()
                .map(|label| {
                    if label.contains('.') {
                        return serde_json::json!({"type": "SOURCE_FILE", "sourceFile": {"name": label}})
                            .to_string();
                    }
                    serde_json::json!({
                        "type": "RULE",
                        "rule": {
                            "name": label,
                            "ruleClass": "rust_library",
                            "ruleInput": [format!("{label}.rs"), format!("{label}.go")],
                            "attribute": [{"name": "data", "type": "LABEL_LIST", "stringListValue": [format!("{label}.go")]}],
                        },
                    })
                    .to_string()
                })
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            String::new()
        };
        self.expressions.borrow_mut().push(expression);
        Ok(QueryResult {
            code: Some(self.code),
            stderr: Vec::new(),
            stdout: stdout.into_bytes(),
        })
    }
}

#[test]
fn the_first_marks_lookup_learns_the_scopes_of_every_phase_still_to_run() {
    let scratch = memo_workspace();
    let root = scratch.path();
    let phases = [vec!["//pkg:a".to_owned()], vec!["//pkg:b".to_owned()]];
    let mut memo = super::ScopeMemo {
        ahead: phases.to_vec(),
        ..super::ScopeMemo::default()
    };
    let queries = RuleQueries::answering(0);
    drop(
        memo.marks(&phases[0], &[], &SourceTree::changing(root), &queries)
            .expect("first phase"),
    );
    assert_eq!(
        queries.expressions.borrow().first().map(String::as_str),
        Some("set(\"//pkg:a\" \"//pkg:b\")")
    );
    let later = memo
        .marks(&phases[1], &[], &SourceTree::changing(root), &NoQueries)
        .expect("the later phase is answered from the learned scopes");
    let elsewhere = memo_workspace();
    assert_eq!(
        super::ScopeMemo::default()
            .marks(
                &phases[1],
                &[],
                &SourceTree::changing(elsewhere.path()),
                &queries
            )
            .expect("fresh"),
        later
    );
}

#[test]
fn marks_come_from_the_owned_sources_and_from_the_package_walk_when_the_scope_fails_to_load() {
    let scratch = memo_workspace();
    let root = scratch.path();
    dx_test_scratch::write(root, "pkg/a.go", "").unwrap();
    let targets = vec!["//pkg:a".to_owned()];
    for (code, walked) in [(0, false), (3, true)] {
        let marks = crate::quality_marks(
            &mut ScopedSources::default(),
            &targets,
            &[],
            &SourceTree::changing(root),
            &RuleQueries::answering(code),
        )
        .expect("marks");
        assert!(marks.extensions.contains(".rs"), "{code}: {marks:?}");
        assert_eq!(
            marks.extensions.contains(".go"),
            walked,
            "{code}: {marks:?}"
        );
    }
}
