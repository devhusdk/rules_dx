use super::support::{exit_code, js_consistency};
use crate::consistency::load_manifest;
use crate::{cmd_consistency, parse_pnpm_lock};
use dx_ecosystems::Language;
use std::path::Path;

const STALE_IMPORTER: &str = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo:\n        specifier: ^1.0.0\n        version: 1.0.0\npackages:\n  foo@1.0.0: {}\n  foo@2.0.0: {}\n";

#[test]
fn js_manifest_concrete_dependency_survives_matching_peer() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("package.json");
    for text in [
        r#"{"dependencies":{"react":"^18.0.0"},"peerDependencies":{"react":">=16"}}"#,
        r#"{"peerDependencies":{"react":">=16"},"dependencies":{"react":"^18.0.0"}}"#,
    ] {
        dx_testing::write(&man, text);
        let deps = load_manifest(Language::Js, &man).expect("parse");
        assert_eq!(deps["react"].spec, "^18.0.0");
        assert_eq!(deps["react"].category, "prod");
        assert!(!deps["react"].peer);
    }
    dx_testing::write(
        &man,
        r#"{"peerDependencies":{"react":">=16"},"devDependencies":{"react":"^18.0.0"}}"#,
    );
    let deps = load_manifest(Language::Js, &man).expect("parse");
    assert_eq!(deps["react"].category, "dev");
    assert!(!deps["react"].peer);
}

#[test]
fn js_manifest_conflicting_concrete_requirements_fail() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("package.json");
    dx_testing::write(
        &man,
        r#"{"dependencies":{"react":"^18.0.0"},"devDependencies":{"react":"^17.0.0"}}"#,
    );
    let err = load_manifest(Language::Js, &man).expect_err("conflict");
    assert!(err.to_string().contains("conflicting"), "{err}");

    dx_testing::write(
        &man,
        r#"{"dependencies":{"react":"^18.0.0"},"devDependencies":{"react":"^18.0.0"}}"#,
    );
    let deps = load_manifest(Language::Js, &man).expect("same spec merges");
    assert_eq!(deps["react"].category, "prod");
}

#[test]
fn js_manifest_marks_peer_and_optional() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("package.json");
    dx_testing::write(
        &man,
        r#"{"dependencies": {"jest": "30.2.0"}, "devDependencies": {"dev": "1"}, "optionalDependencies": {"opt": "1"}, "peerDependencies": {"peer": "1"}}"#,
    );
    let deps = load_manifest(Language::Js, &man).expect("parse");
    assert_eq!(deps["jest"].category, "prod");
    assert_eq!(deps["dev"].category, "dev");
    assert!(deps["opt"].optional);
    assert!(deps["peer"].peer);
}

#[test]
fn js_manifest_peer_only_stays_peer() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("package.json");
    dx_testing::write(
        &man,
        r#"{"peerDependencies":{"react":">=16","opt":"1"},"peerDependenciesMeta":{"opt":{"optional":true}}}"#,
    );
    let deps = load_manifest(Language::Js, &man).expect("parse");
    assert!(deps["react"].peer);
    assert!(deps["opt"].peer);
}

#[test]
fn js_manifest_rejects_malformed_values() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("package.json");
    for text in [
        r#"{"dependencies":{"react":18}}"#,
        r#"{"peerDependencies":{"react":null}}"#,
        r#"{"devDependencies":["react"]}"#,
        r#"{"peerDependencies":"react"}"#,
    ] {
        dx_testing::write(&man, text);
        assert!(load_manifest(Language::Js, &man).is_err(), "{text}");
    }
}

#[test]
fn pnpm_aliases_resolve_to_the_target_package() {
    let lock = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      mine:\n        specifier: npm:real@^1.0.0\n        version: real@1.4.0\npackages:\n  real@1.4.0: {}\n";
    assert_eq!(
        pnpm_check(r#"{"dependencies":{"mine":"npm:real@^1.0.0"}}"#, lock).0,
        0
    );
    let wrong = lock.replace("real@1.4.0\npackages", "other@1.4.0\npackages");
    assert_eq!(
        pnpm_check(r#"{"dependencies":{"mine":"npm:real@^1.0.0"}}"#, &wrong).0,
        1
    );
    let old = lock.replace("1.4.0", "2.0.0");
    assert_eq!(
        pnpm_check(r#"{"dependencies":{"mine":"npm:real@^1.0.0"}}"#, &old).0,
        1
    );
}

fn pnpm_check(manifest: &str, lock: &str) -> (i32, String, String) {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(&dir.path().join("package.json"), manifest);
    dx_testing::write(&dir.path().join("pnpm-lock.yaml"), lock);
    js_consistency(dir.path())
}

#[test]
fn pnpm_handles_flow_multiline_scoped_and_peer_suffixes() {
    let lock = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      '@scope/Name': {specifier: ^1.0.0, version: 1.2.3(react@18.2.0)}\n      react:\n        specifier: ^18.0.0\n        version: 18.2.0\n    devDependencies:\n      dev:\n        specifier: \"1\"\n        version: >-\n          1.0.0\npackages:\n  '@scope/name@1.2.3(react@18.2.0)': {}\n  react@18.2.0: {}\n  dev@1.0.0: {}\n";
    let manifest = r#"{"dependencies":{"@scope/name":"^1.0.0","react":"^18.0.0"},"devDependencies":{"dev":"1"}}"#;
    let (code, _, err) = pnpm_check(manifest, lock);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn pnpm_importer_resolution_beats_package_order() {
    let manifest = r#"{"dependencies":{"foo":"^2.0.0"}}"#;
    let (code, _, err) = pnpm_check(manifest, STALE_IMPORTER);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("stale lock entry for 'foo'"), "{err}");
    let reversed = STALE_IMPORTER.replace(
        "  foo@1.0.0: {}\n  foo@2.0.0: {}\n",
        "  foo@2.0.0: {}\n  foo@1.0.0: {}\n",
    );
    assert_eq!(pnpm_check(manifest, &reversed).0, 1);
}

#[test]
fn pnpm_local_protocols_must_match() {
    let lock = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      lib:\n        specifier: workspace:*\n        version: link:../lib\n";
    assert_eq!(
        pnpm_check(r#"{"dependencies":{"lib":"workspace:*"}}"#, lock).0,
        0
    );
    let registry = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      lib:\n        specifier: workspace:*\n        version: 1.0.0\npackages:\n  lib@1.0.0: {}\n";
    assert_eq!(
        pnpm_check(r#"{"dependencies":{"lib":"workspace:*"}}"#, registry).0,
        1
    );
}

#[test]
fn pnpm_lock_documents_are_read_together() {
    let tools = "---\nlockfileVersion: '9.0'\nimporters:\n  .:\n    packageManagerDependencies:\n      pnpm: {specifier: 11.0.0, version: 11.0.0}\npackages:\n  pnpm@11.0.0: {}\n---\n";
    let project = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo: {specifier: ^1.0.0, version: 1.0.0}\npackages:\n  foo@1.0.0: {}\n";
    let manifest = r#"{"dependencies":{"foo":"^1.0.0"}}"#;
    let (code, _, err) = pnpm_check(manifest, &format!("{tools}{project}"));
    assert_eq!(code, 0, "{err}");
    let (stale_code, _, stale) = pnpm_check(
        r#"{"dependencies":{"foo":"^2.0.0"}}"#,
        &format!("{tools}{project}"),
    );
    assert_eq!(stale_code, 1);
    assert!(stale.contains("stale lock entry for 'foo'"), "{stale}");
}

#[test]
fn pnpm_lock_of_another_format_version_is_refused() {
    let entries = "importers:\n  .:\n    dependencies:\n      foo: {specifier: ^1.0.0, version: 1.0.0}\npackages:\n  foo@1.0.0: {}\n";
    for version in ["", "lockfileVersion: '6.0'\n", "lockfileVersion: 5.4\n"] {
        let (code, _, err) = pnpm_check(
            r#"{"dependencies":{"foo":"^1.0.0"}}"#,
            &format!("{version}{entries}"),
        );
        assert_eq!(code, 1, "{version}");
        assert!(err.contains("lockfileVersion 9.0"), "{version}: {err}");
    }
}

#[test]
fn pnpm_lock_lists_every_version() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("pnpm-lock.yaml");
    dx_testing::write(
        &lock,
        "lockfileVersion: '9.0'\npackages:\n  foo@1.0.0: {}\n  foo@2.0.0: {}\n  '@s/n@1.0.0(x@1)': {}\nsnapshots:\n  foo@2.0.0(y@1): {}\n",
    );
    let parsed = parse_pnpm_lock(&lock).expect("parse");
    assert!(parsed.has_package("foo", "1.0.0"));
    assert!(parsed.has_package("foo", "2.0.0"));
    assert!(parsed.has_package("@S/n", "1.0.0"));
    assert_eq!(parsed.importer_keys().len(), 0);
}

#[test]
fn pnpm_malformed_and_unsupported_locks_are_errors() {
    let manifest = r#"{"dependencies":{"foo":"^1.0.0"}}"#;
    for lock in [
        "- not\n- a mapping\n",
        "lockfileVersion: '9.0'\nimporters: [1]\n",
        "lockfileVersion: '9.0'\nimporters:\n  .: 3\n",
        "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo: 1.0.0\n",
        "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo:\n        specifier: ^1.0.0\n",
        "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo: {specifier: ^1.0.0, version: 1.0.0}\n    devDependencies:\n      foo: {specifier: ^1.0.0, version: 1.1.0}\n",
        "lockfileVersion: '9.0'\nimporters:\n  .: {}\n  ./: {}\n",
        "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo: {specifier: ^1.0.0, version: 1.0.0}\npackages:\n  nokey: {}\n",
        "lockfileVersion: '9.0'\nimporters:\n  other: {}\n",
        "lockfileVersion: '9.0'\nimporters: {",
        "",
    ] {
        let (code, _, err) = pnpm_check(manifest, lock);
        assert_eq!(code, 1, "{lock}: {err}");
    }
    let (code, _, err) = pnpm_check(
        r#"{"dependencies":{"foo":"catalog:"}}"#,
        "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo: {specifier: 'catalog:', version: 1.0.0}\npackages:\n  foo@1.0.0: {}\n",
    );
    assert_eq!(code, 1, "{err}");
}

#[test]
fn pnpm_missing_entry_and_missing_package_fail() {
    let lock = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo:\n        specifier: ^1.0.0\n        version: 1.0.0\npackages:\n  foo@2.0.0: {}\n";
    let (code, _, err) = pnpm_check(r#"{"dependencies":{"foo":"^1.0.0"}}"#, lock);
    assert_eq!(code, 1);
    assert!(err.contains("missing package entry for 'foo'"), "{err}");
    let (bar_code, _, bar_err) = pnpm_check(r#"{"dependencies":{"bar":"^1.0.0"}}"#, lock);
    assert_eq!(bar_code, 1);
    assert!(
        bar_err.contains("missing lock entry for 'bar'"),
        "{bar_err}"
    );
}

#[test]
fn pnpm_selects_the_workspace_subdirectory_importer() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo: {specifier: ^2.0.0, version: 2.0.0}\n  packages/app:\n    dependencies:\n      foo: {specifier: ^1.0.0, version: 1.0.0}\npackages:\n  foo@1.0.0: {}\n  foo@2.0.0: {}\n";
    dx_testing::write(&dir.path().join("pnpm-lock.yaml"), lock);
    dx_testing::write(
        &dir.path().join("package.json"),
        r#"{"dependencies":{"foo":"^2.0.0"}}"#,
    );
    dx_testing::write(
        &dir.path().join("packages/app/package.json"),
        r#"{"dependencies":{"foo":"^1.0.0"}}"#,
    );
    let run = |manifest: &Path| {
        let mut out = String::new();
        let mut err = String::new();
        let code = exit_code(cmd_consistency(
            Language::Js,
            manifest,
            &dir.path().join("pnpm-lock.yaml"),
            &mut out,
            &mut err,
        ));
        (code, err)
    };
    assert_eq!(run(&dir.path().join("package.json")).0, 0);
    assert_eq!(run(&dir.path().join("packages/app/package.json")).0, 0);
    dx_testing::write(
        &dir.path().join("packages/app/package.json"),
        r#"{"dependencies":{"foo":"^2.0.0"}}"#,
    );
    assert_eq!(run(&dir.path().join("packages/app/package.json")).0, 1);
    dx_testing::write(
        &dir.path().join("packages/other/package.json"),
        r#"{"dependencies":{"foo":"^1.0.0"}}"#,
    );
    let (code, err) = run(&dir.path().join("packages/other/package.json"));
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("no importer 'packages/other'"), "{err}");
}

#[test]
fn pnpm_single_project_lock_without_importers_maps_to_root() {
    let lock = "lockfileVersion: '9.0'\ndependencies:\n  foo:\n    specifier: ^1.0.0\n    version: 1.0.0\npackages:\n  foo@1.0.0: {}\n";
    assert_eq!(
        pnpm_check(r#"{"dependencies":{"foo":"^1.0.0"}}"#, lock).0,
        0
    );
}

#[test]
fn pnpm_specifier_drift_is_stale() {
    let lock = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo:\n        specifier: ^1.0.0\n        version: 1.5.0\npackages:\n  foo@1.5.0: {}\n";
    let (code, _, err) = pnpm_check(r#"{"dependencies":{"foo":"^1.2.0"}}"#, lock);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("importer specifier"), "{err}");
}

#[test]
fn pnpm_valid_importer_ignores_unrelated_versions() {
    let ok = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo:\n        specifier: ^2.0.0\n        version: 2.0.0\npackages:\n  foo@2.0.0: {}\n  foo@1.0.0: {}\n  foo@3.0.0: {}\n";
    let manifest = r#"{"dependencies":{"foo":"^2.0.0"}}"#;
    assert_eq!(pnpm_check(manifest, ok).0, 0);
    let reversed = ok.replace(
        "  foo@2.0.0: {}\n  foo@1.0.0: {}\n  foo@3.0.0: {}\n",
        "  foo@3.0.0: {}\n  foo@1.0.0: {}\n  foo@2.0.0: {}\n",
    );
    assert_eq!(pnpm_check(manifest, &reversed).0, 0);
}
