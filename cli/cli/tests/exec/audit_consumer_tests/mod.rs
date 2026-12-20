mod cargo_locks;
mod image_findings;
mod npm_locks;
mod pinned_locks;
mod python_findings;
mod snapshot_ecosystems;

use crate::audit_live_tests::{AuditRunner, seed_yanked};
use crate::test_support::{Harness, PYPROJECT, UV_LOCK, event_codes, finished_event, json_events};
use dx_adopt::dependency_sets::Ecosystem;
use dx_plan::args;

const NO_ADVISORIES: &str = "[]";

fn manifest_of(ecosystem: Ecosystem) -> &'static str {
    ecosystem.manifest_name()
}

fn named(ecosystem: Ecosystem, part: &str) -> &'static str {
    ecosystem
        .registry_names()
        .into_iter()
        .find(|name| name.contains(part))
        .expect("registry name")
}

fn uv_module() -> String {
    let v0 = manifest_of(Ecosystem::Uv);
    let v1 = Ecosystem::Uv.lockfile();
    format!(
        "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", pyproject = \"//apps/frontend:{v0}\", lock = \"//apps/frontend:{v1}\")\nuv.project(hub_name = \"pypi\", pyproject = \"//services/worker:{v0}\", lock = \"//services/worker:{v1}\")\n"
    )
}

fn consumer_harness(name: &str, module: &str, with_locks: bool) -> Harness {
    use core::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let harness = Harness::new(&format!("audit-consumer-{name}-{id}"));
    harness.write_source("MODULE.bazel", module);
    harness.write_source("dx.toml", "");
    seed_yanked(&harness, "pypi", &["anyio", "django", "sqlparse"]);
    harness.write_source(
        &format!("apps/frontend/{}", manifest_of(Ecosystem::Uv)),
        PYPROJECT,
    );
    harness.write_source(
        &format!("services/worker/{}", manifest_of(Ecosystem::Uv)),
        PYPROJECT,
    );
    if with_locks {
        harness.write_source(
            &format!("apps/frontend/{}", Ecosystem::Uv.lockfile()),
            UV_LOCK,
        );
        harness.write_source(
            &format!("services/worker/{}", Ecosystem::Uv.lockfile()),
            UV_LOCK,
        );
    }
    harness
}

fn run_with(argv: &[&str], runner: &AuditRunner, harness: &Harness) -> (i32, String, String) {
    let words: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
    let invocation = args::parse(&words).expect("parse");
    harness.execute_with(&invocation, runner)
}

fn diagnostics(out: &str) -> Vec<serde_json::Value> {
    json_events(out)
        .into_iter()
        .filter(|event| event["event"] == "diagnostic")
        .collect()
}

fn package_licenses(out: &str) -> Vec<(String, String)> {
    diagnostics(out)
        .iter()
        .map(|diagnostic| {
            let package = &diagnostic["package"];
            (
                package["name"].as_str().unwrap_or_default().to_owned(),
                package["license"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

fn text(value: &serde_json::Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn findings(out: &str) -> Vec<(String, String)> {
    diagnostics(out)
        .iter()
        .map(|diagnostic| (text(&diagnostic["rule"]), text(&diagnostic["path"])))
        .collect()
}

fn assert_unassessed(out: &str, set: &str, family: &str, offline: bool) {
    let events = json_events(out);
    let code = if offline {
        "offline_required"
    } else {
        "advisory_refresh_failed"
    };
    assert_eq!(event_codes(&events), [code], "{out}");
    let messages: Vec<String> = events
        .iter()
        .filter(|event| event["event"] == "error")
        .map(|event| text(&event["message"]))
        .collect();
    assert_eq!(messages.len(), 1, "{out}");
    let detail = messages[0]
        .strip_prefix(&format!("audit security: failed to assess {set}: {code}: "))
        .unwrap_or_else(|| panic!("not an assessment failure of {set}: {out}"));
    assert!(detail.contains(&format!("{family} advisories")), "{out}");
    assert!(diagnostics(out).is_empty(), "{out}");
    assert!(!results_complete(out), "{out}");
}

fn results_complete(out: &str) -> bool {
    finished_event(&json_events(out))["results_complete"] == true
}

fn clean_runner() -> AuditRunner {
    AuditRunner::clean()
}
