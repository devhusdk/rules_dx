use super::harness::UV_MODULE;
use super::harness::consumer_harness;
use super::harness::read_bytes;
use super::harness::run_with;
use super::harness::stage;
use super::hex_opam::hex_harness;
use super::hex_opam::opam_harness;
use crate::test_support::Harness;
use crate::update_live::ScriptRunner;
use dx_process::root_lock;
use dx_testing::cli::stderr_diagnostics;
use std::fs;

const PUB_MODULE: &str = "pub = use_extension(\"@rules_dart//dart/pub:extensions.bzl\", \"pub\")\npub.from_lock(name = \"dart_deps\", lock = \"//apps/dart:pubspec.lock\")\n";
const ROOT_LOCK_TEXT: &str = "{}\n";

struct Case {
    files: &'static [(&'static str, Option<&'static str>)],
    harness: fn(&str) -> Harness,
    name: &'static str,
    restored: &'static str,
    set: &'static str,
    staged: &'static [(&'static str, &'static str)],
    step: &'static str,
}

fn uv_harness(name: &str) -> Harness {
    consumer_harness(name, UV_MODULE, true)
}

fn pub_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, PUB_MODULE, false);
    harness.write_source("apps/dart/pubspec.yaml", "name: app\n");
    harness.write_source("apps/dart/pubspec.lock", "packages: {}\n");
    harness
}

fn last_step(argv: &[&str], staged: &[(&str, &str)], harness: &Harness) -> String {
    let probe = ScriptRunner::new(&[]);
    stage(&probe, staged);
    let (code, out, err) = run_with(argv, &probe, harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let calls = probe.calls.borrow();
    ScriptRunner::key_for(calls.last().expect("a launched step"))
}

fn set_files(harness: &Harness, files: &[(&str, Option<&str>)]) {
    for &(rel, text) in files {
        if let Some(content) = text {
            harness.write_source(rel, content);
        } else {
            let at = harness.workspace.join(rel);
            if at.exists() {
                fs::remove_file(&at).expect("remove");
            }
        }
    }
}

fn write_partial(runner: &ScriptRunner, harness: &Harness, rel: &str) {
    runner
        .writes
        .borrow_mut()
        .push((harness.workspace.join(rel), b"partial".to_vec()));
}

#[test]
fn consumer_failed_apply_restores_every_file_its_steps_wrote() {
    let cases = [
        Case {
            name: "uv",
            harness: uv_harness,
            set: "deps-worker",
            staged: &[],
            files: &[("services/worker/uv.lock", Some("version = 1\n"))],
            step: "`uv lock`",
            restored: "services/worker/uv.lock",
        },
        Case {
            name: "uv-first-lock",
            harness: uv_harness,
            set: "deps-worker",
            staged: &[],
            files: &[("services/worker/uv.lock", None)],
            step: "`uv lock`",
            restored: "services/worker/uv.lock",
        },
        Case {
            name: "pub",
            harness: pub_harness,
            set: "dart_deps",
            staged: &[],
            files: &[
                ("apps/dart/pubspec.lock", Some("packages: {}\n")),
                ("apps/dart/pubspec.yaml", Some("name: app\n")),
            ],
            step: "`bazel run @rules_dx//dart/private/tools/lock`",
            restored: "apps/dart/pubspec.lock, apps/dart/pubspec.yaml",
        },
        Case {
            name: "hex-second-step",
            harness: hex_harness,
            set: "deps",
            staged: &[("mix.lock", "%{\"jason\" => 1}\n")],
            files: &[
                ("third_party/elixir/hex.lock.json", Some("{}\n")),
                ("third_party/elixir/mix.lock", Some("%{}\n")),
            ],
            step: "`bazel run @rules_dx//elixir/private/tools/lock`",
            restored: "third_party/elixir/hex.lock.json, third_party/elixir/mix.lock",
        },
    ];
    for case in cases {
        let argv = ["update", "--apply", case.set];
        let harness = (case.harness)(&format!("rollback-{}", case.name));
        let step = last_step(&argv, case.staged, &harness);
        set_files(&harness, case.files);
        harness.write_source(root_lock::ROOT_LOCK, ROOT_LOCK_TEXT);

        let runner = ScriptRunner::new(&[(&step, Some(1i32))]);
        stage(&runner, case.staged);
        write_partial(&runner, &harness, root_lock::ROOT_LOCK);
        for &(rel, _) in case.files {
            write_partial(&runner, &harness, rel);
        }
        let (code, out, err) = run_with(&argv, &runner, &harness);
        assert_eq!(code, 1i32, "{}: {out}{err}", case.name);
        assert_eq!(
            stderr_diagnostics(&err),
            [
                ("update_restored", "MODULE.bazel.lock (restored)"),
                (
                    "update_failed",
                    format!(
                        "failed to update {}: {} exited 1; {} (restored)",
                        case.set, case.step, case.restored
                    )
                    .as_str()
                ),
                (
                    "update_recovery",
                    format!(
                        "recovery: rerun `dx update --apply {}` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back",
                        case.set
                    )
                    .as_str()
                ),
            ],
            "{}: {err}",
            case.name
        );
        for &(rel, before) in case.files {
            let now = fs::read_to_string(harness.workspace.join(rel)).ok();
            assert_eq!(now.as_deref(), before, "{}: {rel}", case.name);
        }
        assert_eq!(
            read_bytes(&harness, root_lock::ROOT_LOCK),
            ROOT_LOCK_TEXT.as_bytes(),
            "{}",
            case.name
        );
    }
}

#[test]
fn consumer_failed_root_lock_refresh_restores_it_and_keeps_the_updated_set() {
    let harness = uv_harness("rollback-root-lock");
    harness.write_source(root_lock::ROOT_LOCK, ROOT_LOCK_TEXT);
    let refresh = root_lock::argv(&dx_process::BazelHead::default()).join(" ");
    let runner = ScriptRunner::new(&[(&refresh, Some(3i32))]);
    write_partial(&runner, &harness, root_lock::ROOT_LOCK);
    write_partial(&runner, &harness, "services/worker/uv.lock");
    let (code, out, err) = run_with(&["update", "--apply", "deps-worker"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "update_failed",
            format!(
                "MODULE.bazel.lock not refreshed: `{refresh}` exited 3; MODULE.bazel.lock (restored); the updated sets keep their changes; fix the error, then run `{refresh}`"
            )
            .as_str()
        )],
        "{err}"
    );
    assert_eq!(
        read_bytes(&harness, root_lock::ROOT_LOCK),
        ROOT_LOCK_TEXT.as_bytes()
    );
    assert_eq!(read_bytes(&harness, "services/worker/uv.lock"), b"partial");
}

#[test]
fn consumer_failed_version_edit_keeps_the_edit_and_restores_the_locks() {
    let argv = ["update", "--apply", "ocaml_app:astring", "0.9.0"];
    let manifest = "ocaml/app/ocaml_app.opam";
    let locks = [
        "ocaml/app/ocaml_app.opam.locked",
        "ocaml/app/opam.lock.json",
    ];
    let harness = opam_harness("rollback-edit");
    let before = locks.map(|rel| read_bytes(&harness, rel));
    let original = read_bytes(&harness, manifest);
    let step = last_step(&argv, &[], &harness);
    let edited = read_bytes(&harness, manifest);
    assert_ne!(edited, original);
    fs::write(harness.workspace.join(manifest), &original).expect("reset");

    let runner = ScriptRunner::new(&[(&step, Some(1i32))]);
    for rel in locks {
        write_partial(&runner, &harness, rel);
    }
    let (code, out, err) = run_with(&argv, &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    let diagnostics = stderr_diagnostics(&err);
    let [("update_failed", message)] = diagnostics[..] else {
        panic!("{diagnostics:?}");
    };
    assert!(message.contains(" exited 1 "), "{message}");
    assert!(
        message.ends_with(&format!("; {} (restored)", locks.join(", "))),
        "{message}"
    );
    assert_eq!(read_bytes(&harness, manifest), edited);
    assert_eq!(locks.map(|rel| read_bytes(&harness, rel)), before);
}
