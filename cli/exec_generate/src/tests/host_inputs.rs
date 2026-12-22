use super::lock_wiring::{module_lock_workspace, write_settled};
use super::*;
use std::io::ErrorKind;
use std::path::PathBuf;

pub(super) fn file_input(path: &Path, text: &str) -> String {
    input("FILE", path, &dx_digest::sha256_hex(text.as_bytes()))
}

pub(super) fn fetch(output_base: &Path, recorded: &str) {
    let marker = output_base.join("external/@+sdk+sdk.marker");
    fs::write(marker, format!("0123\nENV:SDK \\0\n{recorded}\n")).expect("marker");
}

fn input(kind: &str, path: &Path, value: &str) -> String {
    let escaped = path
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace(' ', "\\s");
    format!("{kind}:{escaped} {value}")
}

fn lock(inputs: &[&str]) -> String {
    serde_json::json!({
        "lockFileVersion": 28,
        "moduleExtensions": {"//:sdk.bzl%sdk": {"general": {
            "bzlTransitiveDigest": "0123",
            "recordedInputs": inputs,
        }}},
    })
    .to_string()
}

fn output_base(name: &str) -> (dx_test_scratch::TempDir, PathBuf) {
    let guard = dx_test_scratch::tempdir(name);
    let base = guard.path().join("base");
    fs::create_dir_all(base.join("external")).expect("external");
    (guard, base)
}

#[test]
fn host_inputs_come_from_both_locks_and_every_fetched_repository() {
    let (guard, base) = output_base("dx-host-inputs-records-");
    let workspace = guard.path().join("workspace");
    let kept = guard.path().join("contents/0123/repo");
    fs::create_dir_all(&workspace).expect("workspace");
    fs::create_dir_all(&kept).expect("contents");
    fs::write(
        workspace.join("MODULE.bazel.lock"),
        lock(&["FILE:/etc/a ENOENT", "FILE:@@//:own.txt 0123"]),
    )
    .expect("workspace lock");
    fs::write(
        base.join("MODULE.bazel.lock"),
        lock(&["DIRENTS:/etc/b 0123", "ENV:HOME /root"]),
    )
    .expect("output base lock");
    fetch(&base, "FILE:@@dep+//:x 0123\nDIRTREE:/etc/c 0123");
    dx_os_sys_core::fs::link_dir(&kept, &base.join("external/cached")).expect("cached repository");
    fs::write(
        guard.path().join("contents/0123/repo.recorded_inputs"),
        "0123\nFILE:/etc/d DIR\n",
    )
    .expect("cached record");
    dx_os_sys_core::fs::link_dir(&workspace, &base.join("external/local")).expect("local link");
    let found = super::super::host_inputs::recorded(&workspace, &base).expect("records");
    assert_eq!(
        found.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "DIRENTS:/etc/b 0123",
            "DIRTREE:/etc/c 0123",
            "FILE:/etc/a ENOENT",
            "FILE:/etc/d DIR",
        ]
    );
}

#[test]
fn an_unreadable_record_is_an_error() {
    let (guard, base) = output_base("dx-host-inputs-unreadable-");
    fs::write(base.join("MODULE.bazel.lock"), "{").expect("lock");
    let broken = super::super::host_inputs::recorded(guard.path(), &base).expect_err("broken lock");
    assert_eq!(broken.kind(), ErrorKind::UnexpectedEof);
    let missing = guard.path().join("missing");
    let absent =
        super::super::host_inputs::recorded(guard.path(), &missing).expect_err("no output base");
    assert_eq!(absent.kind(), ErrorKind::NotFound);
}

#[test]
fn a_host_input_holds_until_the_host_changes() {
    // Why: the digest Bazel recorded for a directory with this one entry.
    const LISTED: &str = "aa34583436459152ead39e056dabe37d519ca4a80c2a2d7108b8c309a31fa113";
    let holds = super::super::host_inputs::holds;
    let guard = dx_test_scratch::tempdir("dx-host-inputs-holds-");
    let file = guard.path().join("sdk one.conf");
    let dir = guard.path().join("gcc");
    let absent = input("FILE", &file, "ENOENT");
    assert!(holds(&absent), "a file that is still absent");
    fs::write(&file, "one").expect("write");
    assert!(!holds(&absent), "an absent file that was created");
    let read = file_input(&file, "one");
    assert!(holds(&read), "an unchanged file");
    fs::write(&file, "two").expect("write");
    assert!(!holds(&read), "an edited file");
    assert!(
        holds(&input("DIRENTS", &file.join("sub"), "ENOENT")),
        "a path below a file is absent"
    );
    fs::create_dir_all(dir.join("x86_64-linux-gnu")).expect("dir");
    let listed = input("DIRENTS", &dir, LISTED);
    assert!(holds(&listed), "an unchanged listing");
    assert!(holds(&input("FILE", &dir, "DIR")), "a directory");
    fs::write(dir.join("new"), "").expect("write");
    assert!(!holds(&listed), "a listing with a new entry");
    assert!(
        !holds(&input("DIRTREE", &dir, LISTED)),
        "a tree is never known to be unchanged"
    );
}

#[test]
fn a_changed_host_file_reruns_a_clean_check() {
    let harness = module_lock_workspace("generate-clean-host-file", "check", "{}\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    let host = dx_test_scratch::tempdir("dx-generate-host-file-");
    let sdk = host.path().join("sdk one.conf");
    let launched = |label: &str| {
        let before = harness.build_argv.borrow().len();
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 0i32, "{label}: {out}{err}");
        harness.build_argv.borrow().len() > before
    };
    for text in ["one", "two"] {
        fs::write(&sdk, text).expect("write");
        fetch(&harness.query.output_base, &file_input(&sdk, text));
        assert!(launched(text), "{text}: the host file is new");
        assert!(!launched(text), "{text}: an unchanged host file");
    }
    fs::write(&sdk, "three").expect("write");
    assert!(launched("edit"), "an edited host file reruns generate");
}

#[test]
fn a_check_without_a_known_output_base_is_not_remembered() {
    let harness = module_lock_workspace("generate-clean-no-base", "check", "{}\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    harness.query.script_info("");
    for label in ["first", "second"] {
        let before = harness.build_argv.borrow().len();
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 0i32, "{label}: {out}{err}");
        assert!(harness.build_argv.borrow().len() > before, "{label}");
    }
}
