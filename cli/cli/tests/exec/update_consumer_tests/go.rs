use super::cargo::bazel_verb;
use super::harness::UV_MODULE;
use super::harness::consumer_harness;
use super::harness::read_bytes;
use super::harness::run_with;
use super::harness::stage;
use super::harness::strings_of;
use crate::test_support::Harness;
use crate::update_live::ScriptRunner;
use alloc::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

const GO_FILES: [&str; 3] = [
    "MODULE.bazel",
    "third_party/go/go.mod",
    "third_party/go/go.sum",
];
const GO_MOD: &str = "module example.com/m\n\ngo 1.22\n\nrequire github.com/google/go-cmp v0.7.0\n";

fn go_harness(name: &str) -> Harness {
    let harness = consumer_harness(
        name,
        &format!(
            "{UV_MODULE}go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//third_party/go:go.mod\")\n"
        ),
        true,
    );
    harness.write_source("third_party/go/go.mod", GO_MOD);
    harness.write_source("third_party/go/go.sum", "old\n");
    harness
}

fn go_bytes(harness: &Harness) -> Vec<Vec<u8>> {
    GO_FILES
        .iter()
        .map(|rel| read_bytes(harness, rel))
        .collect()
}

fn go_scratch_out(runner: &ScriptRunner) -> PathBuf {
    let launches = runner.launches.borrow();
    let argv = &launches[0].argv;
    let at = argv.iter().position(|arg| arg == "-C").expect("-C");
    PathBuf::from(&argv[at.saturating_add(1)])
}

#[test]
fn consumer_go_check_runs_go_in_scratch_with_forced_env_and_cleans_up() {
    let harness = go_harness("go-current");
    let before = go_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    stage(&runner, &[("go.sum", "old\n"), ("go.mod", GO_MOD)]);
    let (code, out, err) = run_with(&["update", "go"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("go lockfile current"), "{out}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1);
    let argv = &launches[0].argv;
    let mut head = bazel_verb(&[], "run");
    head.extend(strings_of(&["@rules_dx//go/private/tools:go", "--", "-C"]));
    assert_eq!(argv[..head.len()], head[..], "{argv:?}");
    assert_eq!(
        argv[head.len() + 1..],
        strings_of(&["mod", "download", "all"])[..],
        "{argv:?}"
    );
    let out_dir = PathBuf::from(&argv[head.len()]);
    let scratch = out_dir.parent().expect("scratch").to_path_buf();
    assert!(out_dir.ends_with("out"));
    assert!(!scratch.starts_with(&harness.workspace));
    assert_eq!(launches[0].cwd, harness.workspace);
    assert!(!launches[0].hermetic);
    let env: BTreeMap<&str, &str> = launches[0]
        .env
        .iter()
        .map(|entry| (entry.0.as_str(), entry.1.as_str()))
        .collect();
    assert_eq!(env["GOENV"], "off");
    assert_eq!(env["GOWORK"], "off");
    assert_eq!(env["GOTOOLCHAIN"], "local");
    assert_eq!(env["GOFLAGS"], "-modcacherw");
    for key in ["GOMODCACHE", "GOPATH", "GOCACHE"] {
        let path = Path::new(env[key]);
        assert!(
            path.starts_with(&scratch) && !path.starts_with(&out_dir),
            "{key}"
        );
    }
    assert!(!scratch.exists(), "scratch must be removed: {scratch:?}");
    assert_eq!(go_bytes(&harness), before);
}

#[test]
fn consumer_go_check_with_drift_fails_and_writes_nothing() {
    let harness = go_harness("go-drift");
    let before = go_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    stage(&runner, &[("go.sum", "new\n"), ("go.mod", GO_MOD)]);
    let (code, out, err) = run_with(&["update", "go"], &runner, &harness);
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            1i32,
            "Running update --check for go\ndx update: 1 failed\n",
            "dx: update_failed: failed to check go: stale generated locks: third_party/go/go.sum; run `dx update --apply go`\ndx: update_recovery: recovery: rerun `dx update go` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n"
        )
    );
    assert_eq!(go_bytes(&harness), before);
}

#[test]
fn consumer_go_apply_writes_only_go_sum() {
    let harness = go_harness("go-apply");
    let before = go_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    stage(&runner, &[("go.sum", "new\n"), ("go.mod", GO_MOD)]);
    let (code, out, err) = run_with(&["update", "--apply", "go"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("updated go"), "{out}");
    let after = go_bytes(&harness);
    assert_eq!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert_eq!(after[2], b"new\n");
    assert!(!go_scratch_out(&runner).exists());
}

#[test]
fn consumer_go_changed_go_mod_fails_and_writes_nothing() {
    {
        let (name, files, want) = (
            "mod",
            vec![("go.sum", "new\n"), ("go.mod", "module changed\n")],
            "go changed go.mod",
        );
        let harness = go_harness(&format!("go-{name}"));
        let before = go_bytes(&harness);
        let runner = ScriptRunner::new(&[]);
        stage(&runner, &files);
        let (code, out, err) = run_with(&["update", "--apply", "go"], &runner, &harness);
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        assert!(err.contains(want), "{name}: {err}");
        assert_eq!(go_bytes(&harness), before, "{name}");
    }
}

#[test]
fn consumer_go_failing_run_fails_only_its_set() {
    let harness = go_harness("go-fail");
    let before = go_bytes(&harness);
    let key = ScriptRunner::key_for(&strings_of(&["@rules_dx//go/private/tools:go"]));
    let runner = ScriptRunner::new(&[(key.as_str(), Some(1i32))]);
    stage(&runner, &[("go.sum", "new\n"), ("go.mod", GO_MOD)]);
    let (code, out, err) = run_with(&["update", "--apply", "go"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        format!("{out}{err}").contains("failed to update go"),
        "{out}{err}"
    );
    assert_eq!(go_bytes(&harness), before);
}

#[test]
fn consumer_go_offline_and_package_updates_never_launch() {
    let harness = go_harness("go-offline");
    for (argv, want) in [
        (vec!["update", "--offline", "go"], "offline_required"),
        (
            vec!["update", "--apply", "--offline", "go"],
            "offline_required",
        ),
        (
            vec!["update", "--apply", "go:github.com/google/go-cmp"],
            "whole module graph",
        ),
    ] {
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&argv, &runner, &harness);
        assert_ne!(code, 0i32, "{argv:?}: {out}{err}");
        assert!(runner.launches.borrow().is_empty(), "{argv:?}");
        let text = format!("{out}{err}");
        assert!(text.contains(want), "{argv:?}: {text}");
        assert!(!text.contains("lockfile current"), "{argv:?}");
    }
}

#[test]
fn consumer_go_layout_refusal_never_launches() {
    let replaced = format!("{GO_MOD}\nreplace example.com/x => ../x\n");
    let proxy = "common --repo_env=GOPROXY=https://go.example.com\n";
    for (case, file, text, want) in [
        (
            "go-layout",
            "third_party/go/go.mod",
            replaced.as_str(),
            "local path",
        ),
        ("go-proxy", ".bazelrc", proxy, "GOPROXY"),
    ] {
        let harness = go_harness(case);
        harness.write_source(file, text);
        for mode in ["--output=text", "--apply", "--outdated"] {
            let runner = ScriptRunner::new(&[]);
            let (code, out, err) = run_with(&["update", mode, "go"], &runner, &harness);
            assert_ne!(code, 0i32, "{case} {mode}: {out}{err}");
            assert!(runner.launches.borrow().is_empty(), "{case} {mode}");
            assert!(
                format!("{out}{err}").contains(want),
                "{case} {mode}: {out}{err}"
            );
        }
    }
}
