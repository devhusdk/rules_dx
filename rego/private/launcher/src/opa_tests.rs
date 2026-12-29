use crate::opa::{coverage_args, lcov, opa_args, outcome, parse, resolver_for, run, stage};
use core::fmt::Write as _;
use dx_path_resolve::Resolver;
use dx_process_core::capture::Captured;
use std::fs;
use std::path::{Path, PathBuf};

const GOOD: &str =
    "opa=_main/opa\nfile=_main/a.rego\tpolicy/a.rego\nfile=_main/d.json\tpolicy/d.json\n";

#[test]
fn parses_a_good_descriptor() {
    let parsed = parse(GOOD).unwrap();
    assert_eq!(parsed.opa, "_main/opa");
    assert_eq!(parsed.files.len(), 2);
    assert_eq!(parsed.files[1].1, "policy/d.json");
}

#[test]
fn rejects_bad_descriptors() {
    let cases = [
        "version=1\nopa=x\nfile=a\tb\n",
        "file=a\tb\n",
        "opa=x\nopa=y\nfile=a\tb\n",
        "opa=x\n",
        "opa=x\nbogus=1\nfile=a\tb\n",
        "opa=x\nfile=a b\n",
        "opa=x\nfile=a\tb\nfile=c\tb\n",
        "opa=x\nfile=a\t/abs\n",
        "opa=x\nfile=a\t../up\n",
        "opa=x\nfile=a\tp//q\n",
        "opa=x\nfile=a\tC:/q\n",
        "opa=x\nfile=\tb\n",
    ];
    for case in cases {
        assert!(parse(case).is_err(), "accepted {case:?}");
    }
}

#[test]
fn builds_arguments() {
    let all = opa_args(false, None, &[]);
    assert_eq!(all.first().map(String::as_str), Some("test"));
    assert!(all.iter().any(|arg| arg == "--fail-on-empty"));
    assert_eq!(all.last().map(String::as_str), Some("."));
    assert!(!all.iter().any(|arg| arg == "--run"));

    let filtered = opa_args(false, Some("test_a"), &["--timeout=9s".to_owned()]);
    let run = filtered
        .iter()
        .position(|arg| arg == "--run")
        .expect("--run");
    assert_eq!(filtered[run + 1], "test_a");
    assert!(filtered.iter().any(|arg| arg == "--timeout=9s"));
    assert_eq!(filtered.last().map(String::as_str), Some("."));

    assert!(
        !opa_args(false, Some(""), &[])
            .iter()
            .any(|arg| arg == "--run")
    );
    assert!(!all.iter().any(|arg| arg == "--v0-compatible"));
    assert!(
        opa_args(true, None, &[])
            .iter()
            .any(|arg| arg == "--v0-compatible")
    );
}

#[test]
fn reads_the_v0_line_of_a_descriptor() {
    assert!(
        parse("opa=x\nv0_compatible\nfile=a\tb\n")
            .unwrap()
            .v0_compatible
    );
    assert!(!parse("opa=x\nfile=a\tb\n").unwrap().v0_compatible);
}

fn fake_runfiles(dir: &Path) -> PathBuf {
    let exe = dir.join("tool");
    let src = dir.join("store");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.rego"), "package a\n").unwrap();
    fs::write(src.join("d.json"), "{}\n").unwrap();
    fs::write(
        dir.join("tool.runfiles_manifest"),
        format!(
            "_main/a.rego {}\n_main/d.json {}\n",
            src.join("a.rego").display(),
            src.join("d.json").display()
        ),
    )
    .unwrap();
    exe
}

#[test]
fn stages_from_a_manifest_only_runfiles() {
    let scratch = dx_test_scratch::tempdir("rego_launcher_stage");
    let dir = scratch.path().to_path_buf();
    let exe = fake_runfiles(&dir);
    let resolver = Resolver::for_executable(&exe).unwrap();
    let descriptor = parse(
        GOOD.replace("opa=_main/opa\n", "opa=_main/a.rego\n")
            .as_str(),
    )
    .unwrap();
    let root = dir.join("scratch").join("rego_tree");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("stale.rego"), "package stale\n").unwrap();
    stage(&resolver, &descriptor, &root).unwrap();
    assert!(root.join("policy/a.rego").is_file());
    assert!(root.join("policy/d.json").is_file());
    assert!(!root.join("stale.rego").exists());
}

#[test]
fn names_the_missing_opa() {
    let scratch = dx_test_scratch::tempdir("rego_launcher_noopa");
    let dir = scratch.path().to_path_buf();
    let exe = fake_runfiles(&dir);
    fs::write(dir.join("desc"), GOOD).unwrap();
    let mut manifest = fs::read_to_string(dir.join("tool.runfiles_manifest")).unwrap();
    writeln!(manifest, "_main/desc {}", dir.join("desc").display()).unwrap();
    fs::write(dir.join("tool.runfiles_manifest"), manifest).unwrap();
    let resolver = Resolver::for_executable(&exe).unwrap();
    let error = run(
        &resolver,
        "_main/desc",
        &[],
        None,
        &dir.join("scratch"),
        None,
        None,
    )
    .unwrap_err();
    let text = error.to_string();
    assert!(text.contains("is missing from the runfiles"), "{text}");
    assert!(text.contains("_main/opa"), "{text}");
}

fn inherited_manifest(dir: &Path) -> impl FnOnce() -> std::io::Result<Resolver> {
    let manifest = dir.join("inherited_manifest");
    let target = dir.join("inherited.rego");
    fs::write(&target, "package inherited\n").unwrap();
    fs::write(&manifest, format!("_main/a.rego {}\n", target.display())).unwrap();
    move || Resolver::for_variables(Some(manifest.into_os_string()), None, None)
}

#[test]
fn an_executable_without_runfiles_reads_the_inherited_ones() {
    let scratch = dx_test_scratch::tempdir("rego_launcher_inherited");
    let dir = scratch.path().to_path_buf();
    let bare = dir.join("bin").join("tool.exe");
    fs::create_dir_all(bare.parent().unwrap()).unwrap();
    fs::write(&bare, "binary\n").unwrap();
    let resolver = resolver_for(&bare, inherited_manifest(&dir)).unwrap();
    assert_eq!(
        resolver.lookup("_main/a.rego").unwrap(),
        dir.join("inherited.rego")
    );
}

#[test]
fn the_runfiles_of_the_executable_win_over_the_inherited_ones() {
    let scratch = dx_test_scratch::tempdir("rego_launcher_own");
    let dir = scratch.path().to_path_buf();
    let exe = fake_runfiles(&dir);
    let resolver = resolver_for(&exe, inherited_manifest(&dir)).unwrap();
    assert_eq!(
        resolver.lookup("_main/a.rego").unwrap(),
        dir.join("store").join("a.rego")
    );
}

#[test]
fn no_runfiles_anywhere_names_the_executable() {
    let scratch = dx_test_scratch::tempdir("rego_launcher_none");
    let dir = scratch.path().to_path_buf();
    let bare = dir.join("tool.exe");
    let error = resolver_for(&bare, || Resolver::for_variables(None, None, None)).unwrap_err();
    assert!(error.to_string().contains("tool.exe"), "{error}");
}

#[test]
fn a_killed_opa_keeps_its_output_and_names_the_signal() {
    let mut captured = Captured::new(
        None,
        "opa test".to_owned(),
        Vec::new(),
        b"PASS 1\n".to_vec(),
    );
    captured.signal = Some(9);
    let killed = outcome(&captured);
    assert_eq!(killed.code, 137);
    assert_eq!(killed.stdout, "PASS 1\n");
    assert!(
        killed.stderr.contains("opa was killed by signal 9"),
        "{}",
        killed.stderr
    );
}

#[test]
fn coverage_asks_for_a_json_report_of_the_same_tests() {
    let args = coverage_args(true, Some("test_a"), &["--explain=fails".to_owned()]);
    assert_eq!(
        args,
        [
            "test",
            "--fail-on-empty",
            "--v0-compatible",
            "--run",
            "test_a",
            "--explain=fails",
            "--coverage",
            "--format=json",
            ".",
        ]
    );
}

#[test]
fn writes_a_line_as_covered_when_any_range_on_it_ran() {
    let report = r#"{"files":{"p\\a.rego":{
        "covered":[{"start":{"row":2},"end":{"row":3}}],
        "not_covered":[{"start":{"row":3},"end":{"row":3}},{"start":{"row":5},"end":{"row":5}}]
    }}}"#;
    assert_eq!(
        lcov(report).unwrap(),
        "SF:p/a.rego\nDA:2,1\nDA:3,1\nDA:5,0\nLH:2\nLF:3\nend_of_record\n"
    );
}

#[test]
fn refuses_a_coverage_report_it_cannot_read() {
    for report in [
        "not json",
        "{}",
        r#"{"files":{"a.rego":{"covered":7}}}"#,
        r#"{"files":{"a.rego":{"covered":[{"start":{"row":1}}]}}}"#,
    ] {
        assert!(lcov(report).is_err(), "{report}");
    }
}
