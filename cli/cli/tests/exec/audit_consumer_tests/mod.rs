mod cargo_locks;
mod image_findings;
mod license_sets;
mod no_hubs;
mod npm_locks;
mod pinned_locks;
mod python_findings;
mod snapshot_ecosystems;

use crate::audit_live_tests::{AuditRunner, offline_security, seed_yanked};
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
    seed_yanked(&harness, "pypi", &["anyio", "django", "sqlparse"]);
    if module.contains("uv.project(") {
        for dir in ["apps/frontend", "services/worker"] {
            let manifest = format!("{dir}/{}", manifest_of(Ecosystem::Uv));
            harness.write_source(&manifest, PYPROJECT);
        }
    }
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
    let invocation = args::parse(&offline_security(argv)).expect("parse");
    harness.execute_with(&invocation, runner)
}

fn run_online(argv: &[&str], runner: &AuditRunner, harness: &Harness) -> (i32, String, String) {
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
        .filter(|diagnostic| diagnostic.get("package").is_some())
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

fn vuln_packages(out: &str) -> Vec<serde_json::Value> {
    diagnostics(out)
        .into_iter()
        .map(|diagnostic| diagnostic["package"].clone())
        .collect()
}

fn error_event(out: &str) -> (String, String) {
    let errors: Vec<serde_json::Value> = json_events(out)
        .into_iter()
        .filter(|event| event["event"] == "error")
        .collect();
    assert_eq!(errors.len(), 1, "{out}");
    (text(&errors[0]["code"]), text(&errors[0]["message"]))
}

fn notices(out: &str) -> Vec<(String, String)> {
    json_events(out)
        .iter()
        .filter(|event| event["event"] == "notice")
        .map(|event| (text(&event["code"]), text(&event["message"])))
        .collect()
}

fn sarif_results(sarif: &str) -> Vec<(String, String)> {
    let report: serde_json::Value = serde_json::from_str(sarif).expect("SARIF");
    report["runs"]
        .as_array()
        .expect("SARIF runs")
        .iter()
        .flat_map(|run| run["results"].as_array().cloned().unwrap_or_default())
        .map(|result| {
            (
                text(&result["ruleId"]),
                text(&result["locations"][0]["physicalLocation"]["artifactLocation"]["uri"]),
            )
        })
        .collect()
}

fn assert_unassessed(out: &str, set: &str, family: &str, offline: bool) {
    let code = if offline {
        "offline_required"
    } else {
        "advisory_refresh_failed"
    };
    assert_eq!(event_codes(&json_events(out)), [code], "{out}");
    let (_, message) = error_event(out);
    let detail = message
        .strip_prefix(&format!("audit security: failed to assess {set}: "))
        .unwrap_or_else(|| panic!("not an assessment failure of {set}: {out}"));
    if offline {
        assert_eq!(
            detail,
            format!(
                "no advisory data on disk for {set}: no {family} advisories under .cache/dx/advisory (run once without --offline to download it)"
            )
        );
    } else {
        assert!(
            detail.starts_with(&format!(
                "could not fetch the {family} advisories for {set}: could not fetch file:///"
            )),
            "{out}"
        );
    }
    assert!(diagnostics(out).is_empty(), "{out}");
    assert!(!results_complete(out), "{out}");
}

fn results_complete(out: &str) -> bool {
    finished_event(&json_events(out))["results_complete"] == true
}

fn clean_runner() -> AuditRunner {
    AuditRunner::clean()
}

const MANIFEST: &str = "@{\n    Pester = '5.7.1'\n}\n";
const MANIFEST_DIGEST: &str = "97041380df1871199d53d553bc55f9575e45ad86e551e5eba98ac772353d7c26";

fn hub_lock(ecosystem: Ecosystem, inputs: &serde_json::Value, package: (&str, &str)) -> String {
    let (name, version) = package;
    serde_json::json!({
        "schema": 1,
        "ecosystem": ecosystem.name(),
        "inputs": inputs,
        "packages": [{
            "name": name,
            "version": version,
            "archives": [{"urls": ["https://example.com/a.zip"], "sha256": MANIFEST_DIGEST}],
        }],
    })
    .to_string()
}
