use super::{manifest_for, probe_manifest, probe_manifest_json, runfiles_manifest};
use crate::evidence::required_probes;
use crate::manifest::{Net, checked_dest, failure_probe_name, parse_manifest};
use crate::workspace::consumer_build;
use dx_path::host::Os;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn consumer_paths_stay_inside_the_workspace() {
    assert_eq!(
        checked_dest("examples/a b/BUILD.bazel").unwrap(),
        "examples/a b/BUILD.bazel"
    );
    for bad in [
        "",
        "/etc/passwd",
        "../up",
        "a/../b",
        "a//b",
        "./a",
        "a\\b",
        "a/",
    ] {
        assert!(checked_dest(bad).is_err(), "{bad:?} must be rejected");
    }
}

#[test]
fn manifest_parses_and_resolves_against_the_runfiles_base() {
    let text = json!({
        "label": "//tools/testing/hermetic:cpp_rust",
        "languages": ["cpp", "rust"],
        "module": "hermetic_consumer",
        "repo_name": "my_dx",
        "workspace_dir": "consumer ws",
        "patterns": ["//..."],
        "failures": {},
        "coverage": [],
        "covered": [],
        "files": [{"src": "examples/x.cc", "dest": "examples/x.cc"}],
        "module_fragment": "tools/testing/hermetic/cpp_rust.MODULE.bazel",
        "dx": "cli/cli/dx",
        "module_file": "MODULE.bazel",
        "bazelversion": ".bazelversion",
    })
    .to_string();
    let manifest = parse_manifest(&text, Path::new("/run")).unwrap();
    assert_eq!(manifest.workspace_dir, "consumer ws");
    assert_eq!(manifest.languages, vec!["cpp", "rust"]);
    assert_eq!(
        manifest.files,
        vec![(
            PathBuf::from("/run/examples/x.cc"),
            "examples/x.cc".to_owned()
        )]
    );
    assert_eq!(manifest.dx, PathBuf::from("/run/cli/cli/dx"));
}

#[test]
fn manifest_rejects_escaping_files_and_empty_patterns() {
    let base = json!({
        "label": "//x:y",
        "languages": ["cpp"],
        "module": "m",
        "repo_name": "r",
        "workspace_dir": "ws",
        "patterns": ["//..."],
        "failures": {},
        "coverage": [],
        "covered": [],
        "files": [{"src": "a", "dest": "../a"}],
        "module_fragment": "f",
        "dx": "d",
        "module_file": "MODULE.bazel",
        "bazelversion": ".bazelversion",
    });
    let err = parse_manifest(&base.to_string(), Path::new("/")).unwrap_err();
    assert!(err.contains("inside the workspace"), "{err}");
    let mut empty = base.clone();
    empty["files"] = json!([]);
    empty["patterns"] = json!([]);
    let empty_err = parse_manifest(&empty.to_string(), Path::new("/")).unwrap_err();
    assert!(
        empty_err.contains("no consumer target patterns"),
        "{empty_err}"
    );
    let mut negative = base.clone();
    negative["files"] = json!([]);
    negative["patterns"] = json!(["//...", "-//slow/..."]);
    let negative_err = parse_manifest(&negative.to_string(), Path::new("/")).unwrap_err();
    assert!(
        negative_err.contains("-//slow/... is negative"),
        "{negative_err}"
    );
    let mut no_language = base;
    no_language["files"] = json!([]);
    no_language["languages"] = json!([]);
    let language_err = parse_manifest(&no_language.to_string(), Path::new("/")).unwrap_err();
    assert!(language_err.contains("no languages"), "{language_err}");
    let mut unnamed = no_language;
    unnamed["languages"] = json!(["cpp"]);
    unnamed["label"] = json!("");
    let unnamed_err = parse_manifest(&unnamed.to_string(), Path::new("/")).unwrap_err();
    assert_eq!(
        unnamed_err,
        "manifest field label must be a non-empty string"
    );
}

#[test]
fn the_cpp_rust_target_names_a_real_consumer() {
    let manifest = runfiles_manifest();
    assert_eq!(manifest.label, "//tools/testing/hermetic:cpp_rust");
    assert_eq!(manifest.languages, vec!["cpp", "rust"]);
    assert_eq!(manifest.repo_name, "my_dx");
    assert!(
        manifest.workspace_dir.contains(' '),
        "the workspace path keeps a space"
    );
    let dests: Vec<&str> = manifest
        .files
        .iter()
        .map(|entry| {
            let dest = &entry.1;
            dest.as_str()
        })
        .collect();
    for dest in [
        ".bazelrc",
        "BUILD.bazel",
        "cc/tests/fixtures/adopt_cpp/solo/BUILD.bazel",
        "cc/tests/fixtures/adopt_cpp/solo/pure.cc",
        "cc/tests/fixtures/adopt_cpp/solo/pure.h",
        "cc/tests/fixtures/adopt_cpp/solo/pure_test.cc",
        "rust/tests/fixtures/adopt_rust/solo/BUILD.bazel",
        "rust/tests/fixtures/adopt_rust/solo/src/lib.rs",
        "rust/tests/fixtures/adopt_rust/solo/src/net.rs",
    ] {
        assert!(dests.contains(&dest), "missing consumer file {dest}");
    }
    for entry in &manifest.files {
        let (src, dest) = (&entry.0, &entry.1);
        assert!(src.is_file(), "{src:?} for {dest} is not in the runfiles");
        if dest.ends_with("BUILD.bazel") {
            let original = fs::read_to_string(src).unwrap();
            let text = consumer_build(&original, "my_dx");
            assert!(
                text.contains("@my_dx//") || !original.contains("@rules_dx//"),
                "{dest} loads through the renamed repository"
            );
            assert!(
                !text.contains("@rules_dx//"),
                "{dest} must not use the default name"
            );
        }
    }
}

#[test]
fn manifest_parses_failures_and_coverage() {
    let manifest = probe_manifest();
    assert_eq!(
        manifest.failures,
        vec![
            (
                "//app/cli:cli_indirect".to_owned(),
                "[strict] Using type billing.".to_owned()
            ),
            (
                "//app/lib:lib_without_gson".to_owned(),
                "package com.google.gson does not exist".to_owned()
            ),
        ]
    );
    assert_eq!(manifest.coverage, vec!["//app/..."]);
    assert_eq!(manifest.covered, vec!["app/lib/Lib.java"]);
}

#[test]
fn manifest_generate_defaults_off_and_leads_the_required_probes() {
    let mut json = probe_manifest_json();
    let off = parse_manifest(&json.to_string(), Path::new("/")).unwrap();
    assert!(!off.generate);
    assert_eq!(required_probes(&off, Os::Linux)[0].0, "fetch");
    json["generate"] = json!(true);
    let on = parse_manifest(&json.to_string(), Path::new("/")).unwrap();
    assert!(on.generate);
    let required = required_probes(&on, Os::Linux);
    assert_eq!(required[0].0, "dx_generate");
    assert_eq!(required[0].3, Net::Allowed);
    assert_eq!(required[1].0, "fetch");
}

#[test]
fn manifest_rejects_bad_failures_and_coverage() {
    let cases: Vec<(&str, Value, &str)> = vec![
        ("failures", json!({"app:x": "m"}), "must be a //label"),
        ("failures", json!({"//app:x": ""}), "non-empty marker"),
        ("failures", json!({"//app:x": 3u64}), "non-empty marker"),
        ("failures", json!([]), "failures must be a map"),
        (
            "failures",
            json!({"//app:x.y": "m", "//app:x_y": "m"}),
            "share the probe name fails___app_x_y",
        ),
        ("coverage", json!(["-//app/..."]), "positive //pattern"),
        ("coverage", json!(["app/..."]), "positive //pattern"),
        ("coverage", json!([]), "set together"),
        ("covered", json!([]), "set together"),
        ("covered", json!(["../Lib.java"]), "inside the workspace"),
        ("covered", json!(["app/Other.java"]), "not a consumer file"),
    ];
    for (key, bad, want) in cases {
        let mut text = probe_manifest_json();
        text[key] = bad;
        let err = parse_manifest(&text.to_string(), Path::new("/")).unwrap_err();
        assert!(err.contains(want), "{key}: {err}");
    }
    let mut missing = probe_manifest_json();
    let _unused3 = missing.as_object_mut().unwrap().remove("covered");
    let err = parse_manifest(&missing.to_string(), Path::new("/")).unwrap_err();
    assert_eq!(err, "manifest field covered must be a list");
}

#[test]
fn failure_probe_names_are_sanitized() {
    assert_eq!(
        failure_probe_name("//examples/java-app/cli:cli_indirect"),
        "fails___examples_java-app_cli_cli_indirect"
    );
    assert_eq!(failure_probe_name("//a b:c.d"), "fails___a_b_c_d");
}

#[test]
fn a_manifest_fragment_is_optional() {
    let mut text = json!({
        "label": "//tools/testing/hermetic:c_fixture",
        "languages": ["c"],
        "module": "m",
        "repo_name": "rules_dx",
        "workspace_dir": "ws",
        "patterns": ["//..."],
        "failures": {},
        "coverage": [],
        "covered": [],
        "files": [],
        "module_fragment": "",
        "dx": "d",
        "module_file": "MODULE.bazel",
        "bazelversion": ".bazelversion",
    });
    let manifest = parse_manifest(&text.to_string(), Path::new("/")).unwrap();
    assert_eq!(manifest.module_fragment, None);
    text["module_fragment"] = json!("f");
    let with_fragment = parse_manifest(&text.to_string(), Path::new("/")).unwrap();
    assert_eq!(with_fragment.module_fragment, Some(PathBuf::from("/f")));
}

#[test]
fn manifest_is_msvc_only_for_the_msvc_compiler() {
    let mut manifest = manifest_for("//q:cpp", &["cpp"]);
    assert!(!manifest.is_msvc());
    manifest.compiler = Some(("gcc".to_owned(), "GCC 16".to_owned()));
    assert!(!manifest.is_msvc());
    manifest.compiler = Some(("msvc".to_owned(), "19.44".to_owned()));
    assert!(manifest.is_msvc());
}
