use crate::test_support::Harness;
use crate::test_support::PYPROJECT;
use crate::test_support::UV_LOCK;
use crate::test_support::json_events;
use crate::update_live::ScriptRunner;
use crate::update_live::fake_pinned;
use std::fs;

pub(super) const UV_MODULE: &str = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"deps\", pyproject = \"//apps/frontend:pyproject.toml\", lock = \"//apps/frontend:uv.lock\")\nuv.project(hub_name = \"deps\", pyproject = \"//services/worker:pyproject.toml\", lock = \"//services/worker:uv.lock\")\n";

pub(super) fn uv_call(check: bool, dir: &str) -> Vec<String> {
    let mut argv = vec![fake_pinned("uv"), "lock".to_owned()];
    if check {
        argv.push("--check".to_owned());
    }
    for word in [
        "--directory",
        dir,
        "--no-config",
        "--no-cache",
        "--no-python-downloads",
        "--system-certs",
        "--python",
    ] {
        argv.push(word.to_owned());
    }
    argv.push(fake_pinned("python3"));
    if !check {
        argv.push("--upgrade".to_owned());
    }
    argv
}

pub(super) fn consumer_harness(name: &str, module: &str, with_locks: bool) -> Harness {
    use core::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let harness = Harness::new(&format!("update-consumer-{name}-{id}"));
    harness.write_source("MODULE.bazel", module);
    harness.write_source("apps/frontend/pyproject.toml", PYPROJECT);
    harness.write_source("services/worker/pyproject.toml", PYPROJECT);
    if with_locks {
        harness.write_source("apps/frontend/uv.lock", UV_LOCK);
        harness.write_source("services/worker/uv.lock", UV_LOCK);
    }
    harness
}

pub(super) fn run_with(
    argv: &[&str],
    runner: &ScriptRunner,
    harness: &Harness,
) -> (i32, String, String) {
    let (code, out, err) = run_reporting_lock(argv, runner, harness);
    (code, without_root_lock_notice(&out), err)
}

pub(super) fn run_reporting_lock(
    argv: &[&str],
    runner: &ScriptRunner,
    harness: &Harness,
) -> (i32, String, String) {
    let words: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
    let invocation = dx_plan::args::parse(&words).expect("parse");
    harness.execute_with(&invocation, runner)
}

fn without_root_lock_notice(out: &str) -> String {
    out.split_inclusive('\n')
        .filter(|line| !line.contains(": MODULE.bazel.lock does not exist; "))
        .collect()
}

pub(super) fn run_consumer(argv: &[&str], runner: &ScriptRunner) -> (i32, String, String, Harness) {
    let harness = consumer_harness("sets", UV_MODULE, true);
    let (code, out, err) = run_with(argv, runner, &harness);
    (code, out, err, harness)
}

pub(super) fn read_bytes(harness: &Harness, rel: &str) -> Vec<u8> {
    fs::read(harness.workspace.join(rel)).unwrap_or_else(|error| panic!("{rel}: {error}"))
}

pub(super) fn rewrite_lock(runner: &ScriptRunner, harness: &Harness, rel: &str) {
    let mut bytes = read_bytes(harness, rel);
    bytes.extend_from_slice(b"\n");
    runner
        .writes
        .borrow_mut()
        .push((harness.workspace.join(rel), bytes));
}

pub(super) fn stage(runner: &ScriptRunner, files: &[(&str, &str)]) {
    runner.staged_outputs.borrow_mut().extend(
        files
            .iter()
            .map(|entry| (entry.0.to_owned(), entry.1.as_bytes().to_vec())),
    );
}

pub(super) fn strings_of(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

pub(super) type Outcomes = Vec<(String, String)>;

pub(super) fn set_outcomes(out: &str) -> Outcomes {
    json_events(out)
        .iter()
        .filter_map(|event| {
            let code = event["code"]
                .as_str()
                .filter(|&code| code != "update_unchecked")?;
            let subject = event["correlation"].as_str().map_or_else(
                || {
                    event["scope"]
                        .as_array()
                        .map(|scope| {
                            scope
                                .iter()
                                .filter_map(serde_json::Value::as_str)
                                .collect::<Vec<_>>()
                                .join(",")
                        })
                        .unwrap_or_default()
                },
                |correlation| correlation.trim_start_matches("update:").to_owned(),
            );
            Some((code.to_owned(), subject))
        })
        .collect()
}

pub(super) fn outcomes(pairs: &[(&str, &str)]) -> Outcomes {
    pairs
        .iter()
        .map(|&(code, subject)| (code.to_owned(), subject.to_owned()))
        .collect()
}
