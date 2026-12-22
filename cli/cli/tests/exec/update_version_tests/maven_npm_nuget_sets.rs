use super::harness::assert_unchanged;
use super::harness::read;
use crate::test_support::Harness;
use crate::test_support::events_of_kind;
use crate::test_support::json_events;
use dx_update::backend;

const MAVEN_MODULE: &str = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(\n    name = \"maven\",\n    artifacts = [\"junit:junit:4.13.2\"],\n    lock_file = \"//third_party:maven_install.json\",\n)\nmaven.install(\n    name = \"other\",\n    artifacts = [\"junit:junit:4.12\"],\n)\nuse_repo(maven, \"maven\", \"other\")\n";
const NPM_MODULE: &str = "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//web:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"jobs\", pnpm_lock = \"//jobs:pnpm-lock.yaml\")\n";
const NPM_PACKAGE: &str =
    "{\n  \"name\": \"app\",\n  \"dependencies\": {\n    \"left-pad\": \"1.0.0\"\n  }\n}\n";
const NPM_LOCK: &str = "lockfileVersion: '9.0'\n";
const PAKET_DEPS: &str =
    "source https://api.nuget.org/v3/index.json\nnuget Newtonsoft.Json 12.0.1\n";

fn seed_maven_set(harness: &Harness) {
    harness.write_source("MODULE.bazel", MAVEN_MODULE);
    harness.write_source("third_party/maven_install.json", "{}\n");
}

#[test]
fn consumer_maven_set_edits_only_its_own_install_and_repins() {
    let harness = Harness::new("update-consumer-maven");
    seed_maven_set(&harness);
    let (code, out, err) = harness.run(&["update", "maven:junit:junit", "4.13.3", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("refreshed maven via `dx update --apply maven`"),
        "{out}"
    );
    assert_eq!(
        read(&harness, "MODULE.bazel"),
        MAVEN_MODULE.replace("junit:junit:4.13.2", "junit:junit:4.13.3")
    );
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(runs[0].iter().any(|arg| arg == "run"), "{:?}", runs[0]);
    assert!(
        runs[0].iter().any(|arg| arg == "@maven//:pin"),
        "{:?}",
        runs[0]
    );
    assert_eq!(*harness.seen_env.borrow(), vec![backend::maven_env(true)]);
}

#[test]
fn consumer_maven_set_refusals_write_nothing_and_launch_nothing() {
    let harness = Harness::new("update-consumer-maven-refuse");
    seed_maven_set(&harness);
    let files = [
        ("MODULE.bazel", MAVEN_MODULE),
        ("third_party/maven_install.json", "{}\n"),
    ];
    for (flag, want) in [
        ("--offline", "offline_required"),
        ("--frozen", "frozen_locked"),
    ] {
        let (code, _, err) =
            harness.run(&["update", "maven:junit:junit", "4.13.3", flag, "--apply"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains(want), "{err}");
    }
    assert_unchanged(&harness, &files);
    let module = MAVEN_MODULE.replace("//third_party:maven_install.json", "//:other.json");
    harness.write_source("MODULE.bazel", &module);
    let (code, _, err) = harness.run(&["update", "maven:junit:junit", "4.13.3", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("no widen performed"), "{err}");
    assert_unchanged(&harness, &[("MODULE.bazel", &module), files[1]]);
    assert!(harness.build_argv.borrow().is_empty());
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn consumer_maven_set_refresh_failure_keeps_the_widen() {
    let mut harness = Harness::new("update-consumer-maven-fail");
    harness.bazel_code = 3i32;
    seed_maven_set(&harness);
    let (code, _, err) = harness.run(&["update", "maven:junit:junit", "4.13.3", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update_failed"), "{err}");
    assert_eq!(
        read(&harness, "MODULE.bazel"),
        MAVEN_MODULE.replace("junit:junit:4.13.2", "junit:junit:4.13.3")
    );
    assert_eq!(read(&harness, "third_party/maven_install.json"), "{}\n");
}

#[test]
fn consumer_maven_set_json_reports_widen_then_refresh() {
    let harness = Harness::new("update-consumer-maven-json");
    seed_maven_set(&harness);
    let (code, out, err) = harness.run(&[
        "update",
        "maven:junit:junit",
        "4.13.3",
        "--output=json",
        "--apply",
    ]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let notices = events_of_kind(&events, "notice");
    assert_eq!(notices.len(), 2, "{out}");
    assert_eq!(notices[0]["code"], serde_json::json!("update_widened"));
    assert_eq!(notices[1]["code"], serde_json::json!("update_set_success"));
}

fn seed_npm_set(harness: &Harness, web_package: &str) {
    harness.write_source("MODULE.bazel", NPM_MODULE);
    harness.write_source("web/package.json", web_package);
    harness.write_source("jobs/package.json", NPM_PACKAGE);
    for dir in ["web", "jobs"] {
        harness.write_source(&format!("{dir}/pnpm-lock.yaml"), NPM_LOCK);
    }
}

#[test]
fn consumer_npm_set_widens_one_package_and_chains_a_selective_refresh() {
    let harness = Harness::new("update-consumer-npm");
    seed_npm_set(&harness, NPM_PACKAGE);
    let (code, out, err) = harness.run(&["update", "web:left-pad", "1.3.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("refreshed web:left-pad via `dx update --apply web:left-pad`"),
        "{out}"
    );
    assert_eq!(
        read(&harness, "web/package.json"),
        NPM_PACKAGE.replace("1.0.0", "1.3.0")
    );
    assert_unchanged(
        &harness,
        &[
            ("jobs/package.json", NPM_PACKAGE),
            ("jobs/pnpm-lock.yaml", NPM_LOCK),
        ],
    );
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(runs[0].iter().any(|arg| arg == "left-pad"), "{:?}", runs[0]);
}

#[test]
fn consumer_npm_set_minified_manifest_changes_only_the_dependency() {
    let harness = Harness::new("update-consumer-npm-minified");
    let minified = "{\"name\":\"app\",\"dependencies\":{\"left-pad\":\"1.0.0\",\"zod\":\"3.0.0\"}}";
    seed_npm_set(&harness, minified);
    let (code, out, err) = harness.run(&["update", "web:left-pad", "1.3.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, "web/package.json"),
        minified.replace("\"left-pad\":\"1.0.0\"", "\"left-pad\":\"1.3.0\"")
    );
}

#[test]
fn consumer_npm_set_refresh_failure_keeps_the_widen() {
    let mut harness = Harness::new("update-consumer-npm-fail");
    harness.bazel_code = 3i32;
    seed_npm_set(&harness, NPM_PACKAGE);
    let (code, _, err) = harness.run(&["update", "web:left-pad", "1.3.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("update_failed"), "{err}");
    assert_eq!(
        read(&harness, "web/package.json"),
        NPM_PACKAGE.replace("\"left-pad\": \"1.0.0\"", "\"left-pad\": \"1.3.0\"")
    );
    assert_eq!(read(&harness, "web/pnpm-lock.yaml"), NPM_LOCK);
}

#[test]
fn consumer_nuget_set_edits_paket_dependencies_only_and_names_the_follow_up() {
    let harness = Harness::new("update-consumer-nuget");
    harness.write_source(
        "MODULE.bazel",
        "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\", lock = \"//dotnet:nuget.lock.json\")\n",
    );
    let files = [("dotnet/paket.lock", "NUGET\n")];
    harness.write_source("dotnet/paket.dependencies", PAKET_DEPS);
    for (rel, text) in files {
        harness.write_source(rel, text);
    }
    let (code, _, err) = harness.run(&[
        "update",
        "nuget:Newtonsoft.Json",
        "13.0.3",
        "--frozen",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    assert_unchanged(&harness, &[("dotnet/paket.dependencies", PAKET_DEPS)]);
    let (code_11, out, err_10) = harness.run(&[
        "update",
        "nuget:Newtonsoft.Json",
        "13.0.3",
        "--offline",
        "--apply",
    ]);
    assert_eq!(code_11, 0i32, "{out}{err_10}");
    assert!(
        out.contains("run `paket update` in dotnet, then `dx update --apply nuget`"),
        "{out}"
    );
    assert!(!out.contains("refreshed"), "{out}");
    assert_eq!(
        read(&harness, "dotnet/paket.dependencies"),
        PAKET_DEPS.replace("12.0.1", "13.0.3")
    );
    assert_unchanged(&harness, &files);
    assert!(harness.build_argv.borrow().is_empty());
    assert!(harness.seen_env.borrow().is_empty());
}
