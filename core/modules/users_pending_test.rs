//! Shrink-only ratchet: the modules and patches `dx generate` gives consumers are the ones in patches/users_pending.json, and the list only shrinks (#15298).

use std::collections::BTreeSet;

use dx_module_bazel::ModuleFile;
use serde_json::Value as Json;

const STATUSES: &[&str] = &["merged-upstream", "pr-open", "no-pr", "dx-only"];

/// The module names `USER_MODULES` lists in patches/users.bzl.
fn user_modules(bzl: &str) -> BTreeSet<String> {
    bzl.split("USER_MODULES = {")
        .nth(1)
        .and_then(|rest| rest.split("\n}").next())
        .into_iter()
        .flat_map(str::lines)
        .filter_map(|line| line.trim().strip_prefix('"')?.split('"').next())
        .map(str::to_owned)
        .collect()
}

/// Every `<package>/<file>` patch that an override in MODULE.bazel applies from //patches.
fn consumer_patches(module: &ModuleFile) -> BTreeSet<String> {
    module
        .calls_named("single_version_override")
        .flat_map(|call| call.str_list("patches"))
        .filter_map(|label| {
            let rest = label
                .strip_prefix("@rules_dx")
                .unwrap_or(label)
                .strip_prefix("//patches/")?;
            let (package, file) = rest.split_once(':')?;
            file.ends_with(".patch")
                .then(|| format!("{package}/{file}"))
        })
        .collect()
}

fn strings(value: &Json, what: &str) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("{what} is not a list"))
        .iter()
        .map(|item| {
            item.as_str()
                .unwrap_or_else(|| panic!("{what} has a non-string"))
                .to_owned()
        })
        .collect()
}

/// Every way an entry's fields disagree with its status.
fn entry_problems(key: &str, entry: &Json) -> Vec<String> {
    let status = entry["status"].as_str().unwrap_or("");
    if !STATUSES.contains(&status) {
        return vec![format!("{key}: status must be one of {STATUSES:?}")];
    }
    let has = |field: &str| entry.get(field).is_some();
    let urls = entry
        .get("urls")
        .map(|urls| strings(urls, "urls"))
        .unwrap_or_default();
    let mut problems = Vec::new();
    if urls
        .iter()
        .any(|url| !url.starts_with("https://github.com/"))
    {
        problems.push(format!("{key}: urls must be https://github.com/ links"));
    }
    match status {
        "merged-upstream" | "pr-open" if urls.is_empty() => {
            problems.push(format!("{key}: {status} needs urls"));
        }
        "dx-only" if entry["reason"].as_str().is_none_or(str::is_empty) => {
            problems.push(format!("{key}: dx-only needs a reason"));
        }
        _ => {}
    }
    if status != "dx-only" && has("reason") {
        problems.push(format!("{key}: only dx-only takes a reason"));
    }
    if status == "dx-only" && has("urls") {
        problems.push(format!("{key}: dx-only takes no urls"));
    }
    problems
}

fn differences(what: &str, listed: &BTreeSet<String>, actual: &BTreeSet<String>) -> Vec<String> {
    let mut problems = Vec::new();
    for name in actual.difference(listed) {
        problems.push(format!(
            "{name}: new consumer {what}; send it upstream instead of adding it to patches/users_pending.json"
        ));
    }
    for name in listed.difference(actual) {
        problems.push(format!(
            "{name}: remove it from patches/users_pending.json; it is no longer a consumer {what}"
        ));
    }
    problems
}

/// Every way patches/users_pending.json disagrees with MODULE.bazel and USER_MODULES.
fn problems(module: &ModuleFile, bzl: &str, pending: &Json) -> Vec<String> {
    let listed_modules: Vec<String> = strings(&pending["modules"], "modules");
    let mut sorted = listed_modules.clone();
    sorted.sort();
    sorted.dedup();
    let mut found = Vec::new();
    if sorted != listed_modules {
        found.push("sort and dedupe the modules list in users_pending.json".to_owned());
    }
    found.extend(differences(
        "module",
        &listed_modules.into_iter().collect(),
        &user_modules(bzl),
    ));
    let patches = pending["patches"]
        .as_object()
        .expect("patches is an object");
    found.extend(differences(
        "patch",
        &patches.keys().cloned().collect(),
        &consumer_patches(module),
    ));
    for (key, entry) in patches {
        found.extend(entry_problems(key, entry));
    }
    found
}

#[test]
fn consumers_only_lose_modules_and_patches() {
    let module =
        ModuleFile::parse(&dx_testing::read_runfiles("MODULE.bazel")).expect("parse MODULE.bazel");
    let bzl = dx_testing::read_runfiles("patches/users.bzl");
    let pending: Json =
        serde_json::from_str(&dx_testing::read_runfiles("patches/users_pending.json"))
            .expect("parse users_pending.json");
    let found = problems(&module, &bzl, &pending);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

const MODULE: &str = "single_version_override(module_name = \"a\", patches = [\"//patches/a:one.patch\", \"@rules_dx//patches/a:two.patch\"])\n";
const BZL: &str = "USER_MODULES = {\n    \"a\": \"a\",\n    \"b\": \"b\",\n}\n";
const PENDING: &str = r#"{"modules": ["a", "b"], "patches": {
    "a/one.patch": {"status": "no-pr"},
    "a/two.patch": {"status": "dx-only", "reason": "x"}}}"#;

fn check(module: &str, bzl: &str, pending: &str) -> Vec<String> {
    problems(
        &ModuleFile::parse(module).unwrap(),
        bzl,
        &serde_json::from_str(pending).unwrap(),
    )
}

#[test]
fn matching_state_passes() {
    assert_eq!(check(MODULE, BZL, PENDING), Vec::<String>::new());
}

#[test]
fn a_new_patch_is_rejected() {
    let module = MODULE.replace("two.patch\"", "two.patch\", \"//patches/a:three.patch\"");
    let found = check(&module, BZL, PENDING);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("a/three.patch: new consumer patch"),
        "{found:?}"
    );
}

#[test]
fn a_dropped_patch_must_leave_the_list() {
    let module = MODULE.replace(", \"@rules_dx//patches/a:two.patch\"", "");
    let found = check(&module, BZL, PENDING);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("a/two.patch: remove it"), "{found:?}");
}

#[test]
fn a_new_module_is_rejected() {
    let bzl = BZL.replace("}\n", "    \"c\": \"c\",\n}\n");
    let found = check(MODULE, &bzl, PENDING);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("c: new consumer module"), "{found:?}");
}

#[test]
fn a_dropped_module_must_leave_the_list() {
    let bzl = BZL.replace("    \"b\": \"b\",\n", "");
    let found = check(MODULE, &bzl, PENDING);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("b: remove it"), "{found:?}");
}

#[test]
fn an_entry_must_match_its_status() {
    let pending = PENDING.replace("\"no-pr\"", "\"pr-open\"");
    let found = check(MODULE, BZL, &pending);
    assert_eq!(found, vec!["a/one.patch: pr-open needs urls"]);
    let pending = PENDING.replace("\"reason\": \"x\"", "\"reason\": \"\"");
    let found = check(MODULE, BZL, &pending);
    assert_eq!(found, vec!["a/two.patch: dx-only needs a reason"]);
}
