use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use dx_testing::{Run, command_for, env_file, env_text, path_text, read, scratch_dir, write};

fn runfiles_root() -> PathBuf {
    let base = std::env::var("RUNFILES_DIR")
        .or_else(|_| std::env::var("TEST_SRCDIR"))
        .expect("RUNFILES_DIR or TEST_SRCDIR");
    PathBuf::from(base).join(env_text("TEST_WORKSPACE"))
}

fn zanuda(args: &[&str]) -> Run {
    let stdlib = env_file("STDLIB_CMI");
    let ocamllib = path_text(stdlib.parent().expect("stdlib directory"));
    let mut command = command_for(
        &env_file("ZANUDA"),
        &[("OCAMLLIB", &ocamllib), ("PATH", "")],
    )
    .expect("command");
    command.current_dir(runfiles_root()).args(args);
    dx_testing::run_command(&mut command, std::time::Duration::from_secs(120)).expect("zanuda runs")
}

fn lint(list: &Path, report: &Path) -> Run {
    zanuda(&[
        "-cmt-list",
        &path_text(list),
        "-no-top_file_license",
        "-ordjsonl",
        &path_text(report),
    ])
}

fn rewrite_cmt(list: &Path, cmt: &str, out: &Path) {
    let text: String = read(list)
        .lines()
        .map(|line| {
            let mut fields = line.split('\t');
            let kind = fields.next().expect("kind");
            let source = fields.next().expect("source");
            format!("{kind}\t{source}\t{cmt}\n")
        })
        .collect();
    write(out, &text);
}

#[test]
fn reports_version() {
    let out = zanuda(&["-version"]);
    assert!(out.status.success(), "{}", out.combined());
    assert!(
        out.stdout.split_whitespace().last().is_some_and(|token| {
            let parts: Vec<&str> = token.split('.').collect();
            parts.len() >= 2 && parts.iter().all(|part| part.parse::<u32>().is_ok())
        }),
        "unexpected version: {}",
        out.combined()
    );
}

#[test]
fn dirty_target_reports_listed_source() {
    let scratch = scratch_dir("dirty");
    let report = scratch.join("dirty.jsonl");
    let list = env_file("DIRTY_LIST");
    let out = lint(&list, &report);
    assert!(out.status.success(), "{}", out.combined());
    let findings = read(&report);
    for id in ["if_bool", "list_length_comparisons"] {
        assert!(
            findings.contains(&format!("\"value\":\"{id}\"")),
            "no {id} finding:\n{findings}"
        );
    }
    let listed = read(&list)
        .lines()
        .next()
        .and_then(|line| line.split('\t').nth(1))
        .expect("listed source")
        .to_owned();
    let paths: Vec<&str> = findings
        .split("\"path\":\"")
        .skip(1)
        .map(|rest| rest.split('"').next().expect("path"))
        .collect();
    assert!(!paths.is_empty(), "no finding names a path:\n{findings}");
    for path in paths {
        assert_eq!(path, listed, "finding names {path}, want {listed}");
    }
}

#[test]
fn clean_target_has_no_findings() {
    let scratch = scratch_dir("clean");
    let report = scratch.join("clean.jsonl");
    let out = lint(&env_file("CLEAN_LIST"), &report);
    assert!(out.status.success(), "{}", out.combined());
    let findings = std::fs::read_to_string(&report).unwrap_or_default();
    assert!(findings.is_empty(), "unexpected findings:\n{findings}");
}

#[test]
fn missing_cmt_fails() {
    let scratch = scratch_dir("missing");
    let list = scratch.join("missing.list");
    rewrite_cmt(&env_file("CLEAN_LIST"), "does-not-exist.cmt", &list);
    let out = lint(&list, &scratch.join("missing.jsonl"));
    assert!(!out.status.success(), "{}", out.combined());
}

#[test]
fn corrupt_cmt_fails() {
    let scratch = scratch_dir("corrupt");
    let cmt = scratch.join("corrupt.cmt");
    write(&cmt, "not a cmt file\n");
    let list = scratch.join("corrupt.list");
    rewrite_cmt(&env_file("CLEAN_LIST"), &path_text(&cmt), &list);
    let out = lint(&list, &scratch.join("corrupt.jsonl"));
    assert!(!out.status.success(), "{}", out.combined());
}

/// Lints strict leaves out. The tier files go into user projects, so none may be a house rule.
const EXCLUDED: &[(&str, &str)] = &[
    (
        "top_file_license",
        "ceremony: a license header on every file",
    ),
    (
        "on_offer_prologue",
        "another codebase's convention: a course-specific file layout",
    ),
    (
        "on_offer_epilogue",
        "another codebase's convention: a course-specific file layout",
    ),
    (
        "mutability_check",
        "rule that fights the idiom: flags mutable state the code needs",
    ),
    (
        "no_docs_parsetree",
        "ceremony: documentation comments on every item",
    ),
];

fn tier(var: &str) -> BTreeSet<String> {
    let lines: Vec<String> = read(&env_file(var))
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    let set: BTreeSet<String> = lines.iter().cloned().collect();
    assert_eq!(set.len(), lines.len(), "{var} lists a lint twice");
    set
}

fn real_lints() -> BTreeSet<String> {
    let out = zanuda(&["-help"]);
    out.combined()
        .lines()
        .filter_map(|line| line.trim().strip_prefix("-no-"))
        .filter_map(|rest| rest.split_whitespace().next())
        .filter(|id| *id != "check-filesystem")
        .map(str::to_owned)
        .collect()
}

#[test]
fn strict_is_every_lint_of_the_pinned_zanuda_minus_the_documented_exclusions() {
    let all = real_lints();
    assert!(all.len() > 20, "the lint list did not parse: {all:?}");
    let excluded: BTreeSet<String> = EXCLUDED.iter().map(|(id, _)| (*id).to_owned()).collect();
    let strict = tier("STRICT_TIER");
    assert_eq!(
        excluded.difference(&all).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "excluded lints the pinned zanuda lacks"
    );
    let want: BTreeSet<String> = all.difference(&excluded).cloned().collect();
    assert_eq!(
        want.difference(&strict).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "strict misses lints"
    );
    assert_eq!(
        strict.difference(&want).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "strict lists lints that are excluded or unknown"
    );
}

#[test]
fn standard_is_a_subset_of_strict_made_of_real_lints() {
    let all = real_lints();
    let standard = tier("STANDARD_TIER");
    let strict = tier("STRICT_TIER");
    assert!(!standard.is_empty(), "standard enables nothing");
    assert_eq!(
        standard.difference(&all).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "standard lists lints the pinned zanuda lacks"
    );
    assert_eq!(
        standard.difference(&strict).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "standard lists lints strict lacks"
    );
    assert!(
        standard.len() < strict.len(),
        "standard is not smaller than strict"
    );
}

fn lint_with(
    enabled: &BTreeSet<String>,
    all: &BTreeSet<String>,
    list: &Path,
    report: &Path,
) -> Run {
    let off: Vec<String> = all
        .iter()
        .filter(|id| !enabled.contains(*id))
        .map(|id| format!("-no-{id}"))
        .collect();
    let mut args: Vec<&str> = vec!["-cmt-list"];
    let list_text = path_text(list);
    args.push(&list_text);
    args.extend(off.iter().map(String::as_str));
    args.push("-no-check-filesystem");
    args.push("-ordjsonl");
    let report_text = path_text(report);
    args.push(&report_text);
    zanuda(&args)
}

#[test]
fn the_dirty_fixture_fails_strict_and_standard_ignores_its_style() {
    let all = real_lints();
    let scratch = scratch_dir("tiers");
    let strict = scratch.join("strict.jsonl");
    let out = lint_with(&tier("STRICT_TIER"), &all, &env_file("DIRTY_LIST"), &strict);
    assert!(out.status.success(), "{}", out.combined());
    let found = read(&strict);
    assert!(
        found.contains("\"value\":\"if_bool\""),
        "strict is silent:\n{found}"
    );
    let standard = scratch.join("standard.jsonl");
    let out = lint_with(
        &tier("STANDARD_TIER"),
        &all,
        &env_file("DIRTY_LIST"),
        &standard,
    );
    assert!(out.status.success(), "{}", out.combined());
    let quiet = std::fs::read_to_string(&standard).unwrap_or_default();
    assert!(
        !quiet.contains("\"value\":\"if_bool\""),
        "standard reports style:\n{quiet}"
    );
}

#[test]
fn strict_accepts_the_clean_fixture() {
    let all = real_lints();
    let scratch = scratch_dir("strict_clean");
    let report = scratch.join("strict.jsonl");
    let out = lint_with(&tier("STRICT_TIER"), &all, &env_file("CLEAN_LIST"), &report);
    assert!(out.status.success(), "{}", out.combined());
    let found = std::fs::read_to_string(&report).unwrap_or_default();
    assert!(found.is_empty(), "unexpected findings:\n{found}");
}
