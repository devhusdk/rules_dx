use super::harness::GHA_SHA;
use super::harness::HELLO_CARGO;
use super::harness::read;
use super::harness::seed;
use super::harness::seed_cargo;
use crate::test_support::Harness;
use crate::test_support::event;
use crate::test_support::event_kinds;
use crate::test_support::json_events;
use dx_error::code::ErrorCode;
use std::fs;

const CARGO_TREE: [(&str, &str); 3] = [
    ("cli/a/Cargo.toml", "[dependencies]\nanyhow = \"1\"\n"),
    ("cli/b/Cargo.toml", "[dependencies]\nserde = \"1\"\n"),
    (
        "rust/tests/fixtures/hello/Cargo.toml",
        "[dev-dependencies]\nanyhow = { version = \"1.0\" }\n",
    ),
];

#[test]
fn live_json_emits_planned_or_widened_and_finished() {
    let harness = Harness::new("update-live-json");
    harness.write_source(".bazelversion", "9.2.0\n");
    let (code, out, err) = harness.run(&[
        "update",
        "bazel:.bazelversion",
        "9.3.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(kinds[0], "command_started");
    assert_eq!(kinds[kinds.len() - 1], "command_finished");
    assert!(kinds.contains(&"notice"));
    assert_eq!(
        events.last().expect("finished")["exit_code"],
        serde_json::json!(0i32)
    );
    assert_eq!(err, "", "{err}");
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".bazelversion")).expect("read"),
        "9.3.0\n"
    );
}

fn current_pins() -> Vec<(&'static str, &'static str, &'static str, String)> {
    vec![
        (
            "bazel:rules_cc",
            "0.2.22",
            "MODULE.bazel",
            "bazel_dep(name = \"rules_cc\", version = \"0.2.22\")\n".to_owned(),
        ),
        (
            "dx_crates:anyhow",
            "1.2.3",
            HELLO_CARGO,
            "[dependencies]\nanyhow = \"1.2.3\"\n".to_owned(),
        ),
        (
            "github-actions:actions/checkout",
            GHA_SHA,
            ".github/workflows/ci.yml",
            format!("jobs:\n  b:\n    steps:\n      - uses: actions/checkout@{GHA_SHA} # v5\n"),
        ),
    ]
}

#[test]
fn unchanged_version_reports_no_change_for_every_set() {
    for (selector, version, path, text) in current_pins() {
        let harness = Harness::new("update-no-change-every-set");
        seed(&harness, path, &text);
        let (code, out, err) = harness.run(&["update", selector, version, "--apply"]);
        assert_eq!(code, 0i32, "{selector}: {out}{err}");
        assert!(out.contains("no-change"), "{selector}: {out}");
        assert!(err.is_empty(), "{selector}: {err}");
        let (code_4, out_3, err_3) =
            harness.run(&["update", selector, version, "--output=json", "--apply"]);
        assert_eq!(code_4, 0i32, "{selector}: {out_3}{err_3}");
        let events = json_events(&out_3);
        assert_eq!(
            event(&events, "notice")["code"],
            "update_no_change",
            "{out_3}"
        );
        assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
        assert_eq!(
            fs::read_to_string(harness.workspace.join(path)).expect("manifest"),
            text,
            "{selector}: no-change writes nothing"
        );
        assert!(
            harness.seen_env.borrow().is_empty(),
            "{selector}: no-change refreshes nothing"
        );
    }
}

#[test]
fn unchanged_version_check_reports_no_change_like_apply() {
    for (selector, version, path, text) in current_pins() {
        let harness = Harness::new("update-no-change-check");
        seed(&harness, path, &text);
        let (code, out, err) = harness.run(&["update", selector, version]);
        assert_eq!(code, 0i32, "{selector}: {out}{err}");
        assert!(out.contains("no-change"), "{selector}: {out}");
        assert!(err.is_empty(), "{selector}: {err}");
        let (code_3, out_2, err_2) = harness.run(&["update", selector, version, "--output=json"]);
        assert_eq!(code_3, 0i32, "{selector}: {out_2}{err_2}");
        let events = json_events(&out_2);
        assert_eq!(
            event(&events, "notice")["code"],
            "update_no_change",
            "{out_2}"
        );
        assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
        assert!(
            harness.seen_env.borrow().is_empty(),
            "{selector}: check refreshes nothing"
        );
    }
}

#[test]
fn unchanged_version_under_frozen_and_offline_exits_zero() {
    for flag in ["--frozen", "--offline"] {
        for (selector, version, path, text) in current_pins() {
            let harness = Harness::new("update-no-change-gated");
            seed(&harness, path, &text);
            let (code, out, err) = harness.run(&[
                "update",
                selector,
                version,
                flag,
                "--output=json",
                "--apply",
            ]);
            assert_eq!(code, 0i32, "{selector} {flag}: {out}{err}");
            let events = json_events(&out);
            assert_eq!(
                event(&events, "notice")["code"],
                "update_no_change",
                "{out}"
            );
            assert_eq!(
                fs::read_to_string(harness.workspace.join(path)).expect("manifest"),
                text
            );
            assert!(harness.seen_env.borrow().is_empty(), "{selector} {flag}");
        }
    }
}

#[test]
fn github_actions_writes_only_changed_workflows() {
    let harness = Harness::new("update-gha-only-changed");
    let pinned =
        format!("jobs:\n  b:\n    steps:\n      - uses: actions/checkout@{GHA_SHA} # v5\n");
    harness.write_source(
        ".github/workflows/a.yml",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v4\n",
    );
    harness.write_source(".github/workflows/b.yml", &pinned);
    let (code, out, err) = harness.run(&[
        "update",
        "github-actions:actions/checkout",
        GHA_SHA,
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains(&format!(
            "widened github-actions:actions/checkout to {GHA_SHA} in .github/workflows/a.yml"
        )),
        "{out}"
    );
    assert!(!out.contains("b.yml"), "{out}");
    assert!(
        fs::read_to_string(harness.workspace.join(".github/workflows/a.yml"))
            .expect("workflow")
            .contains(GHA_SHA)
    );
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".github/workflows/b.yml")).expect("workflow"),
        pinned
    );
}

#[test]
fn cargo_check_mode_reports_drift_across_manifests() {
    let harness = Harness::new("update-cargo-check-manifests");
    seed_cargo(&harness, &CARGO_TREE);
    let (code, _, err) = harness.run(&["update", "dx_crates:anyhow", "1.2.3"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains(
            "needs widening to 1.2.3 in cli/a/Cargo.toml, rust/tests/fixtures/hello/Cargo.toml"
        ),
        "{err}"
    );
    for (path, text) in CARGO_TREE {
        assert_eq!(read(&harness, path), text, "check must not write {path}");
    }
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn cargo_without_a_declared_hub_is_an_unknown_set() {
    let harness = Harness::new("update-cargo-no-module");
    harness.write_source(HELLO_CARGO, "[dependencies]\nanyhow = \"1\"\n");
    let (code, _, err) = harness.run(&["update", "dx_crates:anyhow", "1.2.3", "--apply"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(
        err.contains("unknown dependency set \"dx_crates\""),
        "{err}"
    );
    assert_eq!(
        read(&harness, HELLO_CARGO),
        "[dependencies]\nanyhow = \"1\"\n"
    );
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn cargo_path_dependency_in_one_manifest_fails_closed_writing_nothing() {
    let harness = Harness::new("update-cargo-path-dep");
    let tree = [
        CARGO_TREE[0],
        (
            "cli/b/Cargo.toml",
            "[dependencies]\nanyhow = { path = \"../anyhow\" }\n",
        ),
    ];
    seed_cargo(&harness, &tree);
    let (code, _, err) = harness.run(&["update", "dx_crates:anyhow", "1.2.3", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("unsupported manifest shape in cli/b/Cargo.toml"),
        "{err}"
    );
    for (path, text) in tree {
        assert_eq!(read(&harness, path), text, "{path}");
    }
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn default_check_json_reports_drift_without_writing() {
    let harness = Harness::new("update-default-json");
    harness.write_source(".bazelversion", "9.2.0\n");
    let (code, out, err) =
        harness.run(&["update", "bazel:.bazelversion", "9.3.0", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("update_widen_failed"), "{err}");
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".bazelversion")).expect("read"),
        "9.2.0\n",
        "check must not write"
    );
    let events = json_events(&out);
    assert_eq!(
        event(&events, "error")["code"],
        ErrorCode::UpdateWidenFailed.name()
    );
    assert_eq!(
        events.last().expect("finished")["exit_code"],
        serde_json::json!(1i32)
    );
    let (code_2, _, _) = harness.run(&[
        "update",
        "bazel:.bazelversion",
        "9.3.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code_2, 0i32);
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".bazelversion")).expect("read"),
        "9.3.0\n"
    );
}
