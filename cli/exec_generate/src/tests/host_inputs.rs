use super::lock_wiring::{module_lock_workspace, write_settled};
use super::*;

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
