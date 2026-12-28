use super::harness::assert_unchanged;
use super::harness::read;
use crate::test_support::Harness;
use crate::test_support::events_of_kind;
use crate::test_support::json_events;
use dx_update::backend;

const MAVEN_MODULE: &str = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.from_toml(name = \"maven\", libs_versions_toml = \"//third_party:gradle/libs.versions.toml\")\nmaven.install(\n    name = \"maven\",\n    lock_file = \"//third_party:maven_install.json\",\n)\nuse_repo(maven, \"maven\")\n";
const MAVEN_CATALOG_PATH: &str = "third_party/gradle/libs.versions.toml";
const MAVEN_CATALOG: &str =
    "[libraries]\njunit = { module = \"junit:junit\", version = \"4.13.2\" }\n";
const MAVEN_LOCK: &str = "{\"__INPUT_ARTIFACTS_HASH\":1,\"__RESOLVED_ARTIFACTS_HASH\":2}\n";
const NPM_MODULE: &str = "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//web:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"jobs\", pnpm_lock = \"//jobs:pnpm-lock.yaml\")\n";
const NPM_PACKAGE: &str =
    "{\n  \"name\": \"app\",\n  \"dependencies\": {\n    \"left-pad\": \"1.0.0\"\n  }\n}\n";
const NPM_LOCK: &str = "lockfileVersion: '9.0'\n";
const PACKAGES_PROPS: &str = "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"Newtonsoft.Json\" Version=\"12.0.1\" />\n  </ItemGroup>\n</Project>\n";
const NUGET_LOCK: &str = "{}\n";

fn seed_maven_set(harness: &Harness) {
    harness.write_source("MODULE.bazel", MAVEN_MODULE);
    harness.write_source(MAVEN_CATALOG_PATH, MAVEN_CATALOG);
    harness.write_source("third_party/maven_install.json", MAVEN_LOCK);
}

#[test]
fn consumer_maven_set_edits_only_its_own_catalog_and_repins() {
    let harness = Harness::new("update-consumer-maven");
    seed_maven_set(&harness);
    let (code, out, err) = harness.run(&["update", "maven:junit:junit", "4.13.3", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("refreshed maven via `dx update --apply maven`"),
        "{out}"
    );
    assert_eq!(
        read(&harness, MAVEN_CATALOG_PATH),
        MAVEN_CATALOG.replace("4.13.2", "4.13.3")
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
        (MAVEN_CATALOG_PATH, MAVEN_CATALOG),
        ("third_party/maven_install.json", MAVEN_LOCK),
    ];
    let (code, _, err) = harness.run(&[
        "update",
        "maven:junit:junit",
        "4.13.3",
        "--offline",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    assert_unchanged(&harness, &files);
    let module = MAVEN_MODULE.replace("//third_party:maven_install.json", "//:other.json");
    harness.write_source("MODULE.bazel", &module);
    let (unlocked_code, _, unlocked_err) =
        harness.run(&["update", "maven:junit:junit", "4.13.3", "--apply"]);
    assert_eq!(unlocked_code, 1i32, "{unlocked_err}");
    assert!(
        unlocked_err.contains("no widen performed"),
        "{unlocked_err}"
    );
    assert_unchanged(&harness, &[("MODULE.bazel", &module), files[1], files[2]]);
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
        read(&harness, MAVEN_CATALOG_PATH),
        MAVEN_CATALOG.replace("4.13.2", "4.13.3")
    );
    assert_eq!(read(&harness, "third_party/maven_install.json"), MAVEN_LOCK);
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

fn seed_npm_member(harness: &Harness, name: &str, version: &str) -> (String, String) {
    let path = format!("web/{name}/package.json");
    let text = NPM_PACKAGE.replace("1.0.0", version);
    harness.write_source(&path, &text);
    (path, text)
}

#[test]
fn consumer_npm_set_widens_the_members_that_declare_the_package() {
    let harness = Harness::new("update-consumer-npm-members");
    let root = "{\n  \"name\": \"web\"\n}\n";
    seed_npm_set(&harness, root);
    harness.write_source("web/pnpm-workspace.yaml", "packages:\n  - '*'\n");
    let (api, _) = seed_npm_member(&harness, "api", "1.0.0");
    let (catalog, catalog_text) = seed_npm_member(&harness, "catalog", "catalog:");
    let (linked, linked_text) = seed_npm_member(&harness, "linked", "workspace:*");
    let (code, out, err) = harness.run(&["update", "web:left-pad", "1.3.0", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(read(&harness, &api), NPM_PACKAGE.replace("1.0.0", "1.3.0"));
    assert_unchanged(
        &harness,
        &[
            ("web/package.json", root),
            (&catalog, &catalog_text),
            (&linked, &linked_text),
        ],
    );
    let refreshed = harness.build_argv.borrow().concat().join(" ");
    assert!(
        refreshed.ends_with("--recursive update left-pad --lockfile-only --no-save"),
        "{refreshed}"
    );
    let (missing, _, said) = harness.run(&["update", "web:zod", "3.0.0", "--apply"]);
    assert_eq!(missing, 1i32, "{said}");
    assert!(said.contains("in any manifest of set web"), "{said}");
}

fn seed_nuget_set(harness: &Harness) {
    harness.write_source(
        "MODULE.bazel",
        "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\", lock = \"//dotnet:nuget.lock.json\")\nnuget.lock(name = \"nuget_docs\", lock = \"//dotnet/docs:nuget.lock.json\")\n",
    );
    for dir in ["dotnet", "dotnet/docs"] {
        harness.write_source(&format!("{dir}/Directory.Packages.props"), PACKAGES_PROPS);
        harness.write_source(&format!("{dir}/nuget.lock.json"), NUGET_LOCK);
    }
}

#[test]
fn consumer_nuget_set_edits_its_own_props_and_relocks() {
    for (name, dir, other) in [
        ("nuget", "dotnet", "dotnet/docs"),
        ("nuget_docs", "dotnet/docs", "dotnet"),
    ] {
        let harness = Harness::new("update-consumer-nuget");
        seed_nuget_set(&harness);
        let selector = format!("{name}:Newtonsoft.Json");
        let (code, out, err) = harness.run(&["update", &selector, "13.0.3", "--apply"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            out.contains(&format!("refreshed {name} via `dx update --apply {name}`")),
            "{out}"
        );
        assert_eq!(
            read(&harness, &format!("{dir}/Directory.Packages.props")),
            PACKAGES_PROPS.replace("12.0.1", "13.0.3")
        );
        assert_unchanged(
            &harness,
            &[
                (&format!("{other}/Directory.Packages.props"), PACKAGES_PROPS),
                (&format!("{other}/nuget.lock.json"), NUGET_LOCK),
            ],
        );
        let runs = harness.build_argv.borrow();
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert!(
            runs[0]
                .iter()
                .any(|arg| arg == "@rules_dx//csharp/private/tools/lock"),
            "{:?}",
            runs[0]
        );
    }
}

#[test]
fn consumer_nuget_set_offline_refuses_and_writes_nothing() {
    let harness = Harness::new("update-consumer-nuget-offline");
    seed_nuget_set(&harness);
    let (code, _, err) = harness.run(&[
        "update",
        "nuget:Newtonsoft.Json",
        "13.0.3",
        "--offline",
        "--apply",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    assert_unchanged(
        &harness,
        &[
            ("dotnet/Directory.Packages.props", PACKAGES_PROPS),
            ("dotnet/nuget.lock.json", NUGET_LOCK),
        ],
    );
    assert!(harness.build_argv.borrow().is_empty());
    assert!(harness.seen_env.borrow().is_empty());
}
