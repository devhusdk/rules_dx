use super::{CleanStamp, Recorded};
use crate::results::{Collected, SkipNotes};
use dx_output::{DiagnosticEvent, Severity};
use dx_plan::args::{self, AGENT_QUIET_FLAGS, DISCARD_ANALYSIS_FLAGS, QualityRequest};
use dx_plan::plan::QUALITY_SET_ENV;
use dx_plan::resolve::ResolvedScope;
use dx_process::Scope;
use dx_test_scratch::write_settled as write;
use dx_testing::cli::strings;
use std::path::Path;

fn workspace() -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir("dx-quality-clean-");
    write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
    write(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
    write(scratch.path(), "pkg/a.py", "x = 1\n").unwrap();
    write(scratch.path(), "pkg/lib.rs", "fn f() {}\n").unwrap();
    scratch
}

fn request(words: &[&str]) -> QualityRequest {
    args::parse(&strings(words))
        .expect("parse")
        .quality_request()
        .expect("quality request")
}

const HLINT: &str = "hlint: skipped, not pinned for this platform";

fn recorded() -> Recorded {
    Recorded {
        notes: SkipNotes::from([("//pkg:hs".to_owned(), [HLINT.to_owned()].into())]),
        quiet: ["//pkg:srcs".to_owned()].into(),
        targets: ["//pkg:hs".to_owned(), "//pkg:lib".to_owned()].into(),
        tools: strings(&["clippy", "hlint"]),
    }
}

fn scope(words: &[&str]) -> ResolvedScope {
    let targets = strings(words);
    let scope = if targets == ["//..."] {
        Scope::Repository
    } else {
        Scope::Labels(targets.clone())
    };
    ResolvedScope {
        excluded: Vec::new(),
        kept: Vec::new(),
        scope,
        targets,
    }
}

fn stamp(root: &Path, words: &[&str]) -> CleanStamp {
    CleanStamp::lookup(&request(words), root).expect("eligible")
}

fn replayed_in(root: &Path, words: &[&str], targets: &[&str]) -> Option<Recorded> {
    stamp(root, words).recorded(&scope(targets))
}

fn replayed(root: &Path, words: &[&str]) -> Option<Recorded> {
    replayed_in(root, words, &["//..."])
}

#[test]
fn a_clean_run_is_replayed_until_a_source_changes() {
    let scratch = workspace();
    let root = scratch.path();
    stamp(root, &["lint"]).record(&recorded().collected());
    assert_eq!(replayed(root, &["lint"]), Some(recorded()));
    assert!(CleanStamp::hits(
        &request(&["lint"]),
        &scope(&["//..."]),
        root
    ));
    for (rel, text) in [
        ("pkg/lib.rs", "fn f() {} // note\n"),
        ("pkg/a.py", "x = 2\n"),
        ("pkg/BUILD.bazel", "# edit\n"),
        ("pkg/new.txt", "new\n"),
    ] {
        assert!(replayed(root, &["lint"]).is_some(), "{rel}");
        write(root, rel, text).unwrap();
        assert_eq!(replayed(root, &["lint"]), None, "{rel}");
        stamp(root, &["lint"]).record(&recorded().collected());
    }
}

#[test]
fn a_run_with_anything_to_report_is_not_recorded() {
    let diagnostic = DiagnosticEvent::new(Severity::Info, "clippy", "m");
    let changes: [fn(&mut Collected, &DiagnosticEvent); 4] = [
        |collected, _| collected.complete = false,
        |collected, finding| collected.initial.push(finding.clone()),
        |collected, finding| collected.terminal.push(finding.clone()),
        |collected, _| collected.problems.push("lost".to_owned()),
    ];
    for change in changes {
        let scratch = workspace();
        let root = scratch.path();
        let mut collected = recorded().collected();
        change(&mut collected, &diagnostic);
        stamp(root, &["lint"]).record(&collected);
        assert_eq!(replayed(root, &["lint"]), None);
    }
}

#[test]
fn each_phase_and_request_keeps_its_own_stamp() {
    let scratch = workspace();
    let root = scratch.path();
    stamp(root, &["lint"]).record(&recorded().collected());
    assert_eq!(replayed(root, &["format"]), None);
    assert_eq!(replayed(root, &["lint", "--", "--jobs=2"]), None);
    assert_eq!(replayed(root, &["lint"]), Some(recorded()));
}

#[test]
fn output_settings_quiet_flags_and_the_remembered_set_share_the_stamp() {
    let scratch = workspace();
    let root = scratch.path();
    stamp(root, &["lint", "--output=json"]).record(&recorded().collected());
    assert_eq!(replayed(root, &["lint", "--output=text"]), Some(recorded()));
    assert_eq!(
        replayed(root, &["lint", "--output=json", "--max-findings=1"]),
        Some(recorded())
    );
    let whole_set = format!("--repo_env={QUALITY_SET_ENV}=go,rust");
    let mut quiet = request(&["lint", "--", &whole_set, "--jobs=2"]);
    quiet.bazel_options = AGENT_QUIET_FLAGS
        .iter()
        .map(|flag| (*flag).to_owned())
        .chain(quiet.bazel_options)
        .collect();
    CleanStamp::lookup(&quiet, root)
        .expect("eligible")
        .record(&recorded().collected());
    let scoped_set = format!("--repo_env={QUALITY_SET_ENV}=rust");
    assert_eq!(
        replayed(root, &["lint", "--", &scoped_set, "--jobs=2"]),
        Some(recorded())
    );
    assert_eq!(replayed(root, &["lint", "--", "--jobs=3"]), None);
}

#[test]
fn a_scoped_run_replays_the_whole_repo_run_that_checked_its_targets() {
    let scratch = workspace();
    let root = scratch.path();
    let mut discarding = request(&["lint"]);
    discarding.bazel_options = DISCARD_ANALYSIS_FLAGS.map(str::to_owned).to_vec();
    CleanStamp::lookup(&discarding, root)
        .expect("eligible")
        .record(&recorded().collected());
    let lib = Recorded {
        notes: SkipNotes::new(),
        quiet: ["//pkg:srcs".to_owned()].into(),
        targets: ["//pkg:lib".to_owned()].into(),
        tools: recorded().tools,
    };
    assert_eq!(
        replayed_in(root, &["lint", "pkg/lib.rs"], &["//pkg:lib", "//pkg:srcs"]),
        Some(lib)
    );
    let mut reported = recorded();
    reported.quiet.clear();
    assert_eq!(
        replayed_in(
            root,
            &["lint", "//pkg:hs", "//pkg:lib"],
            &["//pkg:hs", "//pkg:lib"]
        ),
        Some(reported)
    );
    assert_eq!(
        replayed_in(root, &["lint", "//pkg:new"], &["//pkg:new"]),
        None
    );
    assert_eq!(
        replayed_in(root, &["lint", "//pkg/..."], &["//pkg/..."]),
        None
    );
    assert_eq!(
        replayed_in(root, &["format", "//pkg:lib"], &["//pkg:lib"]),
        None
    );
    write(root, "pkg/lib.rs", "fn f() { let x = 1; }\n").unwrap();
    assert_eq!(
        replayed_in(root, &["lint", "//pkg:lib"], &["//pkg:lib"]),
        None
    );
}

#[test]
fn a_scoped_run_keeps_the_whole_repo_stamp() {
    let scratch = workspace();
    let root = scratch.path();
    stamp(root, &["lint"]).record(&recorded().collected());
    let mut scoped = recorded();
    scoped.notes.clear();
    scoped.targets = ["//pkg:hs".to_owned()].into();
    stamp(root, &["lint", "//pkg:hs"]).record(&scoped.collected());
    assert_eq!(replayed(root, &["lint"]), Some(recorded()));
}

#[test]
fn only_a_plain_check_is_stamped() {
    let scratch = workspace();
    let root = scratch.path();
    let breaking = format!("{}=main", args::BREAKING_AGAINST_OPTION);
    for words in [
        &["lint", "--apply"][..],
        &["lint", "--online"][..],
        &["lint", "--report=sarif=out.sarif"][..],
        &["lint", "--", &breaking][..],
    ] {
        assert!(
            CleanStamp::lookup(&request(words), root).is_none(),
            "{words:?}"
        );
    }
}
