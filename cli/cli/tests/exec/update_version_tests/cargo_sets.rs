use super::harness::assert_unchanged;
use super::harness::read;
use crate::test_support::Harness;
use crate::test_support::event_codes;
use crate::test_support::event_kinds;
use crate::test_support::events_of_kind;
use crate::test_support::json_events;
use crate::test_support::next_steps;

const CARGO_A: &str =
    "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n";
const CARGO_B: &str =
    "[package]\nname = \"b\"\nversion = \"0.1.0\"\n\n[dependencies]\nanyhow = \"1\"\n";
const CARGO_MEMBER_C: &str = "[workspace]\nmembers = [\"c\"]\n";
const CARGO_SET_MODULE: &str = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//rs/a:Cargo.lock\", cargo_toml = \"//rs/a:Cargo.toml\")\ncrate.from_cargo(name = \"tools\", cargo_lock = \"//rs/b:Cargo.lock\", cargo_toml = \"//rs/b:Cargo.toml\")\nuse_repo(crate, \"crates\", \"tools\")\n";

fn widened_a() -> String {
    CARGO_A.replace("serde = \"1\"", "serde = \"2.0.0\"")
}

fn seed_cargo_set(harness: &Harness) {
    harness.write_source("MODULE.bazel", CARGO_SET_MODULE);
    harness.write_source("rs/a/Cargo.toml", CARGO_A);
    harness.write_source("rs/b/Cargo.toml", CARGO_B);
    harness.write_source("rs/a/Cargo.lock", "version = 4\n");
    harness.write_source("rs/b/Cargo.lock", "version = 4\n");
}

#[test]
fn consumer_cargo_set_widens_its_manifest_only_and_repins_the_workspace() {
    let harness = Harness::new("update-consumer-cargo");
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("widened crates:serde to 2.0.0 in rs/a/Cargo.toml"),
        "{out}"
    );
    assert!(
        out.contains("refreshed crates via `dx update --apply crates`"),
        "{out}"
    );
    assert_eq!(read(&harness, "rs/a/Cargo.toml"), widened_a());
    assert_eq!(read(&harness, "rs/b/Cargo.toml"), CARGO_B);
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let cargo = std::env::temp_dir().join("DX_CARGO_BIN");
    assert_eq!(
        runs[0].first(),
        Some(&cargo.to_string_lossy().into_owned()),
        "{:?}",
        runs[0]
    );
    assert!(
        runs[0].ends_with(&[
            "update".to_owned(),
            "--manifest-path".to_owned(),
            harness
                .workspace
                .join("rs/a/Cargo.toml")
                .to_string_lossy()
                .into_owned(),
        ]),
        "{:?}",
        runs[0]
    );

    assert!(
        harness.seen_env.borrow()[0]
            .iter()
            .any(|(key, _)| key == "CARGO_HOME"),
    );
    assert_eq!(*harness.seen_cwd.borrow(), vec![harness.workspace.clone()]);
}

#[test]
fn consumer_cargo_set_over_two_directories_widens_every_declaring_manifest_and_repins_once() {
    let harness = Harness::new("update-consumer-cargo-multi");
    seed_cargo_set(&harness);
    let root = format!("{CARGO_A}\n{CARGO_MEMBER_C}");
    harness.write_source("rs/a/Cargo.toml", &root);
    harness.write_source("rs/a/c/Cargo.toml", CARGO_A);
    let (code, out, err) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, "rs/a/Cargo.toml"),
        root.replace("\"1\"", "\"2.0.0\"")
    );
    assert_eq!(
        read(&harness, "rs/a/c/Cargo.toml"),
        CARGO_A.replace("\"1\"", "\"2.0.0\"")
    );
    assert_eq!(read(&harness, "rs/b/Cargo.toml"), CARGO_B);
    assert_eq!(harness.build_argv.borrow().len(), 1);
}

#[test]
fn consumer_cargo_set_missing_requirement_is_added_to_the_first_manifest_and_repins() {
    let harness = Harness::new("update-consumer-cargo-missing");
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&["update", "crates:anyhow", "2.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("added crates:anyhow at 2.0.0 to rs/a/Cargo.toml"),
        "{out}"
    );
    assert_eq!(
        read(&harness, "rs/a/Cargo.toml"),
        CARGO_A.replace("[dependencies]\n", "[dependencies]\nanyhow = \"2.0.0\"\n")
    );
    assert_unchanged(&harness, &[("rs/b/Cargo.toml", CARGO_B)]);
    assert_eq!(harness.build_argv.borrow().len(), 1);
}

#[test]
fn consumer_cargo_set_widens_only_the_manifests_that_declare_the_crate() {
    let harness = Harness::new("update-consumer-cargo-partial");
    seed_cargo_set(&harness);
    let root = format!("{CARGO_A}\n{CARGO_MEMBER_C}");
    harness.write_source("rs/a/Cargo.toml", &root);
    harness.write_source("rs/a/c/Cargo.toml", CARGO_B);
    let (code, out, err) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, "rs/a/Cargo.toml"),
        root.replace("\"1\"", "\"2.0.0\"")
    );
    assert_unchanged(
        &harness,
        &[("rs/b/Cargo.toml", CARGO_B), ("rs/a/c/Cargo.toml", CARGO_B)],
    );
    assert_eq!(harness.build_argv.borrow().len(), 1);
}

#[test]
fn consumer_cargo_set_refusals_write_nothing_and_launch_nothing() {
    let harness = Harness::new("update-consumer-cargo-refuse");
    seed_cargo_set(&harness);
    let files = [
        ("rs/a/Cargo.toml", CARGO_A),
        ("rs/b/Cargo.toml", CARGO_B),
        ("rs/a/Cargo.lock", "version = 4\n"),
        ("rs/b/Cargo.lock", "version = 4\n"),
    ];
    let (code, _, err) = harness.run(&["update", "crates:serde", "2.0.0", "--offline", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    let (code_16, _, err_15) =
        harness.run(&["update", "crates:serde", "2.0.0", "--frozen", "--apply"]);
    assert_eq!(code_16, 1i32, "{err_15}");
    assert!(err_15.contains("frozen_locked"), "{err_15}");
    let (code_15, _, err_14) = harness.run(&["update", "crates", "2.0.0", "--apply"]);
    assert_eq!(code_15, 2i32, "{err_14}");
    let (code_14, _, err_13) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--floor",
        "--reason",
        "x",
        "--apply",
    ]);
    assert_ne!(code_14, 0i32, "{err_13}");
    assert_unchanged(&harness, &files);
    harness.write_source(
        "MODULE.bazel",
        &CARGO_SET_MODULE.replace("//rs/a:Cargo.lock", "//rs/a:other.lock"),
    );
    let (code_13, _, err_12) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code_13, 1i32, "{err_12}");
    assert!(err_12.contains("no widen performed"), "{err_12}");
    assert_unchanged(&harness, &files);
    assert!(harness.build_argv.borrow().is_empty());
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn consumer_cargo_set_offline_json_fails_before_widening() {
    let harness = Harness::new("update-consumer-cargo-offline-json");
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--offline",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("no widen performed"), "{err}");
    assert_eq!(read(&harness, "rs/a/Cargo.toml"), CARGO_A);
    assert!(harness.seen_env.borrow().is_empty());
    let events = json_events(&out);
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors[0]["code"], serde_json::json!("offline_required"));
    let finished = events.last().expect("finished");
    assert_eq!(finished["exit_code"], 1i32);
    assert_eq!(finished["results_complete"], false);
}

#[test]
fn file_only_updates_work_offline_with_json_reports() {
    for (selector, version, path, before, after) in [
        (
            "bazel:.bazelversion",
            "9.3.0",
            ".bazelversion",
            "9.2.0\n",
            "9.3.0\n",
        ),
        (
            "github-actions:actions/checkout",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ".github/workflows/ci.yml",
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@v1\n",
            "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        ),
    ] {
        let harness = Harness::new("update-file-offline");
        harness.write_source(path, before);
        let (code, out, err) = harness.run(&[
            "update",
            selector,
            version,
            "--offline",
            "--output=json",
            "--apply",
        ]);
        assert_eq!(code, 0i32, "{selector}: {out}{err}");
        assert_eq!(read(&harness, path), after);
        assert!(harness.seen_env.borrow().is_empty());
        let events = json_events(&out);
        let notices = events_of_kind(&events, "notice");
        assert!(
            notices.iter().any(|n| n["code"] == "update_widened"),
            "{out}"
        );
        assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
    }
}

#[test]
fn consumer_cargo_set_refresh_failure_keeps_the_widen_and_check_reports_drift() {
    let mut harness = Harness::new("update-consumer-cargo-fail");
    harness.bazel_code = 3i32;
    seed_cargo_set(&harness);
    let (code, _, err) = harness.run(&["update", "crates:serde", "2.0.0"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update drift"), "{err}");
    assert_unchanged(&harness, &[("rs/a/Cargo.toml", CARGO_A)]);
    assert!(harness.build_argv.borrow().is_empty());
    let (code_12, _, err_11) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code_12, 1i32, "{err_11}");
    assert_eq!(read(&harness, "rs/a/Cargo.toml"), widened_a());
    assert_eq!(read(&harness, "rs/b/Cargo.toml"), CARGO_B);
}

#[test]
fn consumer_cargo_set_launch_failure_keeps_the_widen() {
    let mut harness = Harness::new("update-consumer-cargo-launch-fail");
    harness.io_error = true;
    seed_cargo_set(&harness);
    let (code, _, err) = harness.run(&["update", "crates:serde", "2.0.0", "--apply"]);
    assert_eq!(code, dx_error::EXIT_INFRA, "{err}");
    assert!(err.contains("update_failed"), "{err}");
    assert!(err.contains("widen kept"), "{err}");
    assert_eq!(
        next_steps(&err),
        ["fix the error above and run `dx update --apply crates`."],
        "{err}"
    );
    assert_eq!(read(&harness, "rs/a/Cargo.toml"), widened_a());
    assert_eq!(read(&harness, "rs/b/Cargo.toml"), CARGO_B);
}

#[test]
fn consumer_cargo_set_signalled_refresh_keeps_the_widen() {
    let mut harness = Harness::new("update-consumer-cargo-signalled");
    harness.signalled = true;
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("signal"), "{err}");
    assert!(
        event_codes(&json_events(&out)).contains(&"update_widened"),
        "{out}"
    );
    assert_eq!(read(&harness, "rs/a/Cargo.toml"), widened_a());
}

#[test]
fn consumer_cargo_set_json_reports_widen_then_refresh() {
    let harness = Harness::new("update-consumer-cargo-json");
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(kinds[0], "command_started");
    assert_eq!(kinds[kinds.len() - 1], "command_finished");
    let notices = events_of_kind(&events, "notice");
    assert_eq!(notices.len(), 2, "{out}");
    assert_eq!(notices[0]["code"], serde_json::json!("update_widened"));
    assert_eq!(notices[1]["code"], serde_json::json!("update_set_success"));
    assert_eq!(err, "", "{err}");
}

#[test]
fn consumer_cargo_set_json_refresh_failure_reports_widen_then_error() {
    let mut harness = Harness::new("update-consumer-cargo-json-fail");
    harness.bazel_code = 2i32;
    seed_cargo_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "crates:serde",
        "2.0.0",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("update_failed"), "{err}");
    let kinds_owned = event_kinds(&json_events(&out)).join(",");
    assert!(kinds_owned.contains("notice"), "{out}");
    assert!(kinds_owned.contains("error"), "{out}");
}
