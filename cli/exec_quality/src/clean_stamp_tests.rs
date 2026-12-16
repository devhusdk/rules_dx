use super::{CleanStamp, Recorded};
use crate::results::Collected;
use dx_output::{DiagnosticEvent, Severity};
use dx_plan::args::{self, QualityRequest};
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

fn recorded() -> Recorded {
    Recorded {
        notes: strings(&["hlint: skipped, not pinned for this platform"]),
        targets: ["//pkg:lib".to_owned()].into(),
        tools: strings(&["clippy"]),
    }
}

fn stamp(root: &Path, words: &[&str]) -> CleanStamp {
    CleanStamp::lookup(&request(words), root).expect("eligible")
}

fn replayed(root: &Path, words: &[&str]) -> Option<Recorded> {
    stamp(root, words).recorded()
}

#[test]
fn a_clean_run_is_replayed_until_a_source_changes() {
    let scratch = workspace();
    let root = scratch.path();
    stamp(root, &["lint"]).record(&recorded().collected());
    assert_eq!(replayed(root, &["lint"]), Some(recorded()));
    assert!(CleanStamp::hits(&request(&["lint"]), root));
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
    assert_eq!(replayed(root, &["lint", "//pkg:lib"]), None);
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
