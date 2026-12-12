use crate::consumer::{
    RULES_DX_FLAGS, rules_dx_module, seed_lock_json, seed_rules_dx_lock, write_rules_dx_config,
};
use std::fs;

const LOCK: &str = r#"{
  "lockFileVersion": 28,
  "registryFileHashes": {"https://bcr.bazel.build/a": "abc"},
  "selectedYankedVersions": {"x@1": "why"},
  "moduleExtensions": {"//:ext.bzl%ext": {"general": {}}},
  "facts": {"@@mod+//:ext.bzl%ext": {"sums": "abc"}},
  "factsVersions": {}
}"#;

#[test]
fn rules_dx_module_keeps_attrs_and_alias() {
    let text = rules_dx_module(", version = \"1\"", "bazel_dep(name = \"lib\")\n");
    assert!(text.contains("repo_name = \"rules_dx\""), "{text}");
    assert!(text.contains("version = \"1\""), "{text}");
    assert!(text.ends_with("bazel_dep(name = \"lib\")\n"), "{text}");
}

#[test]
fn seed_lock_json_keeps_registry_hashes_and_facts_and_empties_extensions() {
    let seeded: serde_json::Value =
        serde_json::from_str(&seed_lock_json(LOCK).expect("seed")).expect("json");
    let original: serde_json::Value = serde_json::from_str(LOCK).expect("json");
    assert_eq!(seeded["lockFileVersion"], 28i32);
    for key in [
        "registryFileHashes",
        "selectedYankedVersions",
        "facts",
        "factsVersions",
    ] {
        assert_eq!(seeded[key], original[key], "{key}");
    }
    assert_eq!(seeded["moduleExtensions"], serde_json::json!({}));
}

#[test]
fn seed_lock_json_rejects_unusable_locks() {
    for (lock, needle) in [
        ("not json", "MODULE.bazel.lock"),
        ("[]", "not a JSON object"),
        (r#"{"facts": {"k": 1}}"#, "lockFileVersion"),
        (r#"{"lockFileVersion": 28}"#, "facts"),
        (r#"{"lockFileVersion": 28, "facts": {}}"#, "facts"),
    ] {
        let error = seed_lock_json(lock).expect_err(lock);
        assert!(error.contains(needle), "{lock}: {error}");
    }
}

#[test]
fn seed_rules_dx_lock_writes_the_consumer_lock() {
    let rules = dx_test_scratch::tempdir("dx-seed-rules-");
    let root = dx_test_scratch::tempdir("dx-seed-root-");
    fs::write(rules.path().join("MODULE.bazel.lock"), LOCK).expect("write lock");
    seed_rules_dx_lock(root.path(), rules.path());
    let text = fs::read_to_string(root.path().join("MODULE.bazel.lock")).expect("read");
    assert_eq!(text, seed_lock_json(LOCK).expect("seed"));
}

#[test]
fn rules_dx_config_names_every_flag() {
    let dir = dx_test_scratch::tempdir("dx-nested-config-");
    write_rules_dx_config(dir.path());
    let build = fs::read_to_string(dir.path().join("config/BUILD.bazel")).unwrap_or_default();
    for &(name, _) in RULES_DX_FLAGS {
        assert!(build.contains(&format!("name = \"{name}\"")), "{build}");
    }
}
