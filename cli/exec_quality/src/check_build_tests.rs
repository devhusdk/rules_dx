use alloc::collections::BTreeSet;
use dx_plan::args::Command;
use dx_plan::resolve::{QueryResult, QueryRunner, ResolvedScope};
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
        capability: None,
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
        failing: [Command::Format, Command::Lint]
            .map(|command| (command, failing.map(owned)))
            .into(),
        failures: None,
        unread: 2,
    }
}

fn owned(failing: &[(Option<&str>, Option<&str>)]) -> BTreeSet<super::Failing> {
    failing
        .iter()
        .map(|(label, aspect)| (label.map(str::to_owned), aspect.map(str::to_owned)))
        .collect()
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
fn a_combined_aspect_reads_each_phase_from_its_own_capability_groups() {
    let mut build = shared_build([labels(&["//..."]), labels(&["//..."])], None);
    for (member, capability) in build.members.iter_mut().zip(["format", "lint"]) {
        member.aspects.clear();
        member.capability = Some(capability.to_owned());
    }
    let failed = [(Some("//a:x"), Some("q:bundles.bzl%check"))];
    build.failing = vec![
        (Command::Format, Some(owned(&[]))),
        (Command::Lint, Some(owned(&failed))),
    ];
    let format = build.foreign(Command::Format);
    assert_eq!(format.capability.as_deref(), Some("format"));
    assert!(format.aspects.is_empty(), "{format:?}");
    assert_eq!(
        build.foreign(Command::Lint).capability.as_deref(),
        Some("lint")
    );
    assert_eq!(
        (
            build.phase_code(Command::Format),
            build.phase_code(Command::Lint)
        ),
        (0i32, 1i32),
        "a lint failure leaves format clean"
    );
    build.failing[0].1 = None;
    assert_eq!(build.phase_code(Command::Format), 1i32, "unreadable events");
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
    dx_test_scratch::write(
        root,
        "dx.toml",
        "schema_version = 1\n[scope]\nexclude = [\"//pkg:a\"]\n",
    )
    .unwrap();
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
    let first = memo.marks(&targets, &[], root, &NoQueries).expect("first");
    dx_test_scratch::write(root, "pkg/b.go", "").unwrap();
    assert_eq!(
        memo.marks(&targets, &[], root, &NoQueries).expect("again"),
        first
    );
    let fresh = super::ScopeMemo::default()
        .marks(&targets, &[], root, &NoQueries)
        .expect("fresh");
    assert_ne!(fresh, first);
}
