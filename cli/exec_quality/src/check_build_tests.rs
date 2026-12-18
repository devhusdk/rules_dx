use dx_plan::args::Command;
use dx_plan::resolve::{QueryResult, QueryRunner, ResolvedScope, ScopedSources};
use std::io;
use std::path::{Path, PathBuf};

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
        bep: PathBuf::from("unused.json"),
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
    assert_eq!(format.aspects, ["q:f.bzl%lint".to_owned()].into());
    let lint = build.foreign(Command::Lint);
    assert_eq!(lint.labels, ["//a:g".to_owned()].into());
    let same = shared_build([labels(&["//..."]), labels(&["//..."])], None);
    assert!(same.foreign(Command::Format).labels.is_empty());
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

fn scope_query<'query>(
    workspace: &'query Path,
    runner: &'query dyn QueryRunner,
) -> super::ScopeQuery<'query> {
    super::ScopeQuery {
        options: &[],
        runner,
        startup: &[],
        vars: Vec::new(),
        workspace,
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
        .resolve(&targets, &[], root, &NoQueries)
        .expect("first");
    dx_test_scratch::write(root, "dx.toml", "[scope]\nexclude = [\"//pkg:a\"]\n").unwrap();
    assert_eq!(
        memo.resolve(&targets, &[], root, &NoQueries)
            .expect("again"),
        first
    );
    let fresh = super::ScopeMemo::default()
        .resolve(&targets, &[], root, &NoQueries)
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
        .marks(&targets, &scope_query(root, &NoQueries))
        .expect("first");
    dx_test_scratch::write(root, "pkg/b.go", "").unwrap();
    assert_eq!(
        memo.marks(&targets, &scope_query(root, &NoQueries))
            .expect("again"),
        first
    );
    let fresh = super::ScopeMemo::default()
        .marks(&targets, &scope_query(root, &NoQueries))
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
        } else if expression.starts_with("kind('source file'") {
            labels.join("\n")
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
        memo.marks(&phases[0], &scope_query(root, &queries))
            .expect("first phase"),
    );
    assert_eq!(
        queries.expressions.borrow().first().map(String::as_str),
        Some("set(\"//pkg:a\" \"//pkg:b\")")
    );
    let later = memo
        .marks(&phases[1], &scope_query(root, &NoQueries))
        .expect("the later phase is answered from the learned scopes");
    let elsewhere = memo_workspace();
    assert_eq!(
        super::ScopeMemo::default()
            .marks(&phases[1], &scope_query(elsewhere.path(), &queries))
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
        let (marks, settled) = crate::quality_marks(
            &mut ScopedSources::default(),
            &targets,
            &[],
            root,
            &RuleQueries::answering(code),
        )
        .expect("marks");
        assert!(marks.contains(".rs"), "{code}: {marks:?}");
        assert_eq!(marks.contains(".go"), walked, "{code}: {marks:?}");
        assert_eq!(settled, !walked, "{code}");
    }
}

fn settled_workspace() -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir("dx-scope-marks-");
    for (rel, text) in [
        ("MODULE.bazel", "module(name = \"w\")\n"),
        ("pkg/BUILD.bazel", ""),
        ("pkg/a.rs", ""),
    ] {
        dx_test_scratch::write_settled(scratch.path(), rel, text).unwrap();
    }
    scratch
}

#[test]
fn a_fresh_memo_reuses_settled_marks_until_an_input_or_option_changes() {
    let scratch = settled_workspace();
    let root = scratch.path();
    let targets = vec!["//pkg:a".to_owned()];
    let queries = RuleQueries::answering(0);
    let first = super::ScopeMemo::default()
        .marks(&targets, &scope_query(root, &queries))
        .expect("first");
    assert_eq!(
        super::ScopeMemo::default()
            .marks(&targets, &scope_query(root, &NoQueries))
            .expect("recorded"),
        first
    );
    let options = vec!["--config=ci".to_owned()];
    let configured = super::ScopeQuery {
        options: &options,
        ..scope_query(root, &NoQueries)
    };
    drop(
        super::ScopeMemo::default()
            .marks(&targets, &configured)
            .expect_err("another option asks Bazel"),
    );
    dx_test_scratch::write_settled(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
    drop(
        super::ScopeMemo::default()
            .marks(&targets, &scope_query(root, &NoQueries))
            .expect_err("an edit asks Bazel"),
    );
}

#[test]
fn marks_from_a_partial_query_are_not_reused() {
    let scratch = settled_workspace();
    let root = scratch.path();
    let targets = vec!["//pkg:a".to_owned()];
    drop(
        super::ScopeMemo::default()
            .marks(&targets, &scope_query(root, &RuleQueries::answering(3)))
            .expect("partial"),
    );
    drop(
        super::ScopeMemo::default()
            .marks(&targets, &scope_query(root, &NoQueries))
            .expect_err("a partial result asks Bazel again"),
    );
}
