use crate::test_support::Harness;
use std::fs;

const SPLIT_MODULE: &str = "# floor: equals tested\nbazel_dep(name = \"rules_cc\", version = \"0.2.21\")\nsingle_version_override(\n    module_name = \"rules_cc\",\n    version = \"0.2.21\",\n)\n";

#[test]
fn live_bazel_file_only_has_no_refresh_launch() {
    let harness = Harness::new("update-live-bazel-fileonly");
    harness.write_source(".bazelversion", "9.2.0\n");
    let (code, out, err) = harness.run(&["update", "bazel:.bazelversion", "9.3.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("widened bazel:.bazelversion to 9.3.0"),
        "{out}"
    );
    assert!(out.contains("flag-diff"), "{out}");
    assert!(!out.contains("automatically"), "{out}");
    assert!(err.is_empty(), "{err}");
    assert!(
        harness.seen_env.borrow().is_empty(),
        "file-only chains nothing"
    );
}

#[test]
fn live_bazel_module_edits_one_literal_version_atomically() {
    let harness = Harness::new("update-live-bazel-module");
    let before = "module(name = 'demo')\n\n# bazel_dep(name = \"rules_cc\", version = \"0.0.1\")\nNOTE = \"bazel_dep(name = 'rules_cc', version = '0.0.2')\"\nbazel_dep(\n    version = '0.2.21',  # ) \" (\n    name = 'rules_cc',\n    repo_name = \"cc\",\n)\nbazel_dep(name = \"rules_rust\", version = V)\n";
    let after = before.replace("'0.2.21'", "'0.2.22'");
    harness.write_source("MODULE.bazel", before);
    let read = || fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
    let (code, _, err) = harness.run(&["update", "bazel:rules_cc", "0.2.22"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update drift"), "{err}");
    assert_eq!(read(), before, "check must not write");
    let (code_9, out, err_8) = harness.run(&["update", "bazel:rules_cc", "0.2.22", "--apply"]);
    assert_eq!(code_9, 0i32, "{out}{err_8}");
    assert!(out.contains("widened bazel:rules_cc to 0.2.22"), "{out}");
    assert_eq!(read(), after);
    let (code_8, out_5, err_7) = harness.run(&["update", "bazel:rules_cc", "0.2.22", "--apply"]);
    assert_eq!(code_8, 0i32, "{out_5}{err_7}");
    assert_eq!(read(), after, "second run is a no-op");
    {
        let (selector, reason) = (
            "bazel:rules_rust",
            "bazel_dep \"rules_rust\" at line 10 has a computed version",
        );
        let (code_7, _, err_6) = harness.run(&["update", selector, "1.0.0", "--apply"]);
        assert_eq!(code_7, 1i32, "{err_6}");
        assert!(err_6.contains(reason), "{err_6}");
        assert_eq!(read(), after, "{selector} must not write");
    }
    harness.write_source(
        "MODULE.bazel",
        "bazel_dep(name = 'rules_cc', version = '0.2.21'\n",
    );
    let (code_6, _, err_5) = harness.run(&["update", "bazel:rules_cc", "0.2.22", "--apply"]);
    assert_eq!(code_6, 2i32, "{err_5}");
    assert!(
        err_5.contains("MODULE.bazel does not parse at line"),
        "{err_5}"
    );
    assert_eq!(read(), "bazel_dep(name = 'rules_cc', version = '0.2.21'\n");
}

#[test]
fn live_bazel_update_moves_the_floor_and_the_tested_override_together() {
    let harness = Harness::new("update-live-bazel-floor");
    harness.write_source("MODULE.bazel", SPLIT_MODULE);
    let read = || fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
    let (code, out, err) = harness.run(&["update", "bazel:rules_cc", "0.2.22", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(read(), SPLIT_MODULE.replace("0.2.21", "0.2.22"));
}
