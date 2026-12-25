use super::harness::CONSUMER_MODULE;
use super::harness::HELLO_CARGO;
use super::harness::read;
use super::harness::seed;
use crate::test_support::Harness;
use crate::test_support::event;
use crate::test_support::json_events;
use dx_error::code::ErrorCode;
use std::fs;

#[test]
fn undeclared_set_selectors_exit_two_and_list_valid_names() {
    let harness = Harness::new("update-consumer-builtin");
    harness.write_source("MODULE.bazel", CONSUMER_MODULE);
    let (code, _, err) = harness.run(&["update", "cargo:anyhow", "1.2.3", "--apply"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(
        err.contains("expected pypi-frontend, bazel, containers, github-actions"),
        "{err}"
    );
}

#[test]
fn unknown_set_without_module_bazel_writes_nothing() {
    let harness = Harness::new("update-unknown-no-module");
    harness.write_source("package.json", "{}\n");
    let (code, _, err) = harness.run(&["update", "npm:react", "1.0.0", "--apply"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("unknown dependency set \"npm\""), "{err}");
    assert_eq!(read(&harness, "package.json"), "{}\n");
}

#[test]
fn unreadable_and_non_utf8_manifests_fail_without_refresh() {
    for json in [false, true] {
        for invalid_utf8 in [false, true] {
            let harness = Harness::new("update-unreadable");
            if invalid_utf8 {
                dx_atomic_fs::write_atomic(&harness.workspace.join(".bazelversion"), &[0xffu8])
                    .expect("invalid bytes");
            }
            let output = if json {
                "--output=json"
            } else {
                "--output=text"
            };
            let (code, out, err) =
                harness.run(&["update", "bazel:.bazelversion", "9.3.0", output, "--apply"]);
            assert_eq!(code, 1i32, "{out}{err}");
            assert!(err.contains(if invalid_utf8 {
                "not valid UTF-8"
            } else {
                "cannot read"
            }));
            assert!(harness.seen_env.borrow().is_empty());
            if json {
                let events: Vec<serde_json::Value> = out
                    .lines()
                    .map(|line| serde_json::from_str(line).expect("event"))
                    .collect();
                assert_eq!(events[1]["code"], ErrorCode::UpdateWidenFailed.name());
                assert_eq!(events.last().expect("finished")["exit_code"], 1i32);
            }
        }
    }
}

#[test]
fn unreadable_bazelversion_is_infra() {
    let harness = Harness::new("update-bazelversion-dir");
    fs::create_dir_all(harness.workspace.join(".bazelversion")).expect("directory");
    let (code, out, err) = harness.run(&[
        "update",
        "bazel:.bazelversion",
        "9.3.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 36i32, "{out}{err}");
    let events: Vec<serde_json::Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).expect("event"))
        .collect();
    assert_eq!(events.last().expect("finished")["exit_code"], 36i32);
}

#[test]
fn frozen_widen_needed_fails_before_any_manifest_write() {
    {
        let (selector, version, path, before) = (
            "dx_crates:demo",
            "1.2.3",
            HELLO_CARGO,
            "[dependencies]\ndemo = \"1\"\n",
        );
        let harness = Harness::new("update-frozen-widen");
        seed(&harness, path, before);
        let (code, out, err) = harness.run(&[
            "update",
            selector,
            version,
            "--frozen",
            "--output=json",
            "--apply",
        ]);
        assert_eq!(code, 1i32, "{selector}: {out}{err}");
        assert!(
            err.contains(&format!("dx: {}: ", ErrorCode::FrozenLocked.name())),
            "{selector}: {err}"
        );
        assert!(
            err.contains("no manifest changes performed"),
            "{selector}: {err}"
        );
        assert!(
            !err.contains("offline_required"),
            "{selector}: frozen stays independent: {err}"
        );
        assert_eq!(
            fs::read_to_string(harness.workspace.join(path)).expect("manifest"),
            before,
            "{selector}: frozen must not widen"
        );
        assert!(
            harness.seen_env.borrow().is_empty(),
            "{selector}: frozen launches nothing"
        );
        let events = json_events(&out);
        assert_eq!(
            event(&events, "error")["code"],
            ErrorCode::FrozenLocked.name()
        );
        let finished = events.last().expect("finished");
        assert_eq!(finished["event"], "command_finished");
        assert_eq!(finished["exit_code"], 1i32);
        assert_eq!(finished["results_complete"], false);
    }
}

#[test]
fn dry_run_rejects_bad_selector_and_version() {
    let harness = Harness::new("update-dryrun-bad-selector");
    let (code, _, err) = harness.run(&["update", "crates", "1.2.3"]);
    assert_eq!(code, 2i32, "{err}");
    let harness_2 = Harness::new("update-dryrun-bad-version");
    let (code_10, _, err_9) = harness_2.run(&["update", "dx_crates:anyhow", "nope!!!"]);
    assert_eq!(code_10, 2i32, "{err_9}");
}

#[test]
fn go_update_leaves_a_malformed_go_mod_unchanged() {
    let harness = Harness::new("update-go-malformed");
    let before = "module example.com/root\nrequire (\n\texample.com/demo v1.2.0 // v1.0.0\n";
    harness.write_source("third_party/go/go.mod", before);
    let (code, out, err) = harness.run(&[
        "update",
        "go:example.com/demo",
        "1.3.0",
        "--offline",
        "--apply",
    ]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert_eq!(
        fs::read_to_string(harness.workspace.join("third_party/go/go.mod")).expect("read"),
        before
    );
}
