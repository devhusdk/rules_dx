use super::*;
use crate::ecosystem::swift;
use alloc::collections::BTreeMap;
use core::error::Error;
use core::fmt::Write as _;
use dx_ecosystems::Language;
use dx_error::{DxError, ErrorKind};
use std::env;
#[cfg(unix)]
use std::ffi::OsStr;
use std::fs;
use std::io::Error as IoError;
use std::path::{Path, PathBuf};

const MODULE_EMPTY: &str = "maven.install(\n    artifacts = [],\n    lock_file = \"//third_party/jvm:maven_install.json\",\n)\n";

const MODULE_JUNIT: &str = "maven.install(\n    artifacts = [\n        \"junit:junit:4.13.2\",\n    ],\n    lock_file = \"//third_party/jvm:maven_install.json\",\n)\n";

const RENAMED_MANIFEST: &str =
    "[dependencies]\njson = { package = \"serde_json\", version = \"1\" }\n";

const STALE_IMPORTER: &str = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      foo:\n        specifier: ^1.0.0\n        version: 1.0.0\npackages:\n  foo@1.0.0: {}\n  foo@2.0.0: {}\n";

const SYN_TWO_VERSIONS: &str = "[[package]]\nname = \"syn\"\nversion = \"1.0.109\"\n\n[[package]]\nname = \"syn\"\nversion = \"2.0.48\"\n";

#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn a_source_whose_name_is_not_utf8_is_scanned() {
    use std::os::unix::ffi::OsStrExt as _;
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let name = OsStr::from_bytes(b"caf\xe9.rs");
    fs::write(dir.path().join(name), "use serde::Serialize;\n").expect("write");
    let usages = find_usages(Language::Rust, dir.path(), &["serde".to_owned()]).expect("scan");
    assert!(usages["serde"].src);
}

#[test]
fn a_source_with_a_byte_order_mark_counts_its_first_import() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(&dir.path().join("app.py"), "\u{feff}import requests\n");
    let usages = find_usages(Language::Python, dir.path(), &["requests".to_owned()]).expect("scan");
    assert!(usages["requests"].src);
}

#[test]
fn a_starred_manifest_matches_any_stem() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    assert!(!usage::holds(dir.path(), "*.opam"));
    fs::write(dir.path().join("app.opam"), "").expect("manifest");
    assert!(usage::holds(dir.path(), "*.opam"));
}

#[test]
fn a_symlink_back_to_an_ancestor_is_not_walked() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(&dir.path().join("src/lib.rs"), "fn main() {}\n");
    dx_testing::link_dir(dir.path(), &dir.path().join("src/loop")).expect("link");
    let files = usage::collect_sources(dir.path(), None).expect("walk");
    assert_eq!(files, vec![dir.path().join("src/lib.rs")]);
    dx_testing::write(&dir.path().join("main.go"), "package main\n");
    let found = missing::go_files(dir.path()).expect("walk");
    assert_eq!(found, vec![dir.path().join("main.go")]);
}

#[test]
fn an_unreadable_go_source_fails_the_missing_scan() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let manifest = dir.path().join("go.mod");
    dx_testing::write(&manifest, "module example.com/app\n\ngo 1.22\n");
    let locked = dir.path().join("main.go");
    let partner = dir.path().join("partner");
    fs::create_dir_all(&partner).expect("partner");
    dx_testing::link_dir(&partner, &locked).expect("link");
    fs::remove_dir(&partner).expect("remove partner");
    dx_testing::link_dir(&locked, &partner).expect("link back");
    let found = find_missing_go(&manifest, dir.path(), &[]);
    assert_unreadable_sources(found.expect_err("unreadable source"), &locked);
}

#[test]
fn a_source_path_that_is_not_a_directory_fails_the_listing() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let locked = dir.path().join("src");
    dx_testing::write(&locked, "package main\n");
    let listed = usage::list_dir(&locked);
    assert_unreadable_sources(listed.expect_err("not a directory"), &locked);
}

#[test]
fn a_source_path_that_is_a_directory_fails_the_read() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let locked = dir.path().join("locked.rs");
    fs::create_dir_all(&locked).expect("mkdir");
    let read = usage::read_source(&locked);
    assert_unreadable_sources(read.expect_err("directory read as source"), &locked);
}

#[test]
fn ansible_consistency_rejects_a_collection_the_lock_lacks() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let manifest = dir.path().join("requirements.yml");
    let lock = dir.path().join("ansible.lock.json");
    dx_testing::write(
        &manifest,
        "collections:\n  - name: ansible.posix\n    version: 2.2.2\n  - name: ansible.utils\n    version: 5.1.2\n",
    );
    dx_testing::write(
        &lock,
        r#"{"packages": [{"name": "ansible.posix", "version": "2.2.1"}]}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Ansible,
        &manifest,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_ne!(code, 0);
    assert!(
        err.contains("missing lock entry for 'ansible.utils'"),
        "{err}"
    );
    assert!(
        err.contains("stale lock entry for 'ansible.posix'"),
        "{err}"
    );
}

#[test]
fn ansible_fixture_checks_the_lock_and_reports_the_missing_collection() {
    assert_eq!(consistency(Language::Ansible, "mixed"), 0);
    let base = testdata_root().join("ansible/mixed");
    let lock = parse_ansible_lock(&base.join("ansible.lock.json")).expect("parse");
    assert_eq!(lock["community.docker"], "3.10.0");
    let (unused, missing) = unused_and_missing(Language::Ansible);
    assert_eq!(unused, ["community.general"]);
    assert_eq!(missing, ["community.docker"]);
}

#[test]
fn ansible_manifest_reads_named_and_bare_collections() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let manifest = dir.path().join("requirements.yml");
    dx_testing::write(
        &manifest,
        "---\ncollections:\n  - name: ansible.posix\n    version: \"2.2.2\"\n  - community.general\nroles:\n  - name: geerlingguy.java\n",
    );
    let deps = parse_ansible_manifest(&manifest).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["ansible.posix", "community.general"]);
    assert_eq!(deps["ansible.posix"].spec, "2.2.2");
    assert_eq!(deps["community.general"].spec, "*");
    dx_testing::write(&manifest, "collections: ansible.posix\n");
    let _error = parse_ansible_manifest(&manifest).unwrap_err();
}

fn assert_unreadable_sources(error: DepcheckError, path: &Path) {
    assert!(
        matches!(&error, DepcheckError::SourcesIo { path: at, .. } if at == path),
        "{error:?}"
    );
    let message = error.to_string();
    assert!(message.contains(&path.display().to_string()), "{message}");
    assert_eq!(DxError::from(error).kind(), ErrorKind::Infra);
}

fn assert_unused_and_missing(eco: Language, unused: &[&str], missing: &[(&str, &str, usize)]) {
    let base = testdata_root().join(eco_dir(eco)).join("mixed");
    let manifest = base.join(manifest_name(eco));
    let lock = base.join(lock_name(eco));
    assert_eq!(consistency(eco, "mixed"), 0);
    let unused_found = find_unused(eco, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused_found.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, unused);
    let missing_found = find_missing(eco, &manifest, &lock, &base, &[]).expect("missing");
    let got: Vec<(&str, &str, usize)> = missing_found
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(got, missing);
}

#[test]
fn beam_test_files_are_recognised() {
    assert!(is_test_file(Language::Elixir, Path::new("a/foo_test.exs")));
    assert!(!is_test_file(Language::Elixir, Path::new("a/lib/foo.ex")));
    assert!(is_test_file(Language::Erlang, Path::new("a/foo_SUITE.erl")));
    assert!(!is_test_file(Language::Erlang, Path::new("a/src/foo.erl")));
}

#[test]
fn cc_manifest_and_lock() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("cc_deps.toml");
    dx_testing::write(
        &man,
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nsha256 = \"abc\"\nscope = \"prod\"\n",
    );
    let deps = parse_cc_manifest(&man).expect("parse");
    assert_eq!(deps["greet"].spec, "1.0.0");
    assert_eq!(deps["greet"].sha256, "abc");
    let lock = dir.path().join("cc_lock.json");
    dx_testing::write(
        &lock,
        r#"{"packages": {"greet": {"version": "1.0.0", "sha256": "abc"}}}"#,
    );
    let pkgs = parse_cc_lock(&lock).expect("parse");
    assert_eq!(pkgs["greet"], "1.0.0");
}

#[test]
fn cc_missing_sha256_fails() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("cc_deps.toml"),
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nscope = \"prod\"\n",
    );
    dx_testing::write(
        &dir.path().join("cc_lock.json"),
        r#"{"packages": {"greet": {"version": "1.0.0", "sha256": "abc"}}}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Cc,
        &dir.path().join("cc_deps.toml"),
        &dir.path().join("cc_lock.json"),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("missing sha256"));
}

#[test]
fn cc_pair_checks_sha256_through_the_shared_body() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let manifest = dir.path().join("cc_deps.toml");
    let lock = dir.path().join("cc_lock.json");
    dx_testing::write(
        &manifest,
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nsha256 = \"abc\"\nscope = \"prod\"\n",
    );
    dx_testing::write(
        &lock,
        r#"{"packages": {"greet": {"version": "1.0.0", "sha256": "abc"}}}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(consistency::check_pair(
        consistency::lock_pair(Language::Cc, &manifest, &lock),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
    dx_testing::write(
        &manifest,
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nsha256 = \"def\"\nscope = \"prod\"\n",
    );
    out.clear();
    err.clear();
    let stale_code = exit_code(consistency::check_pair(
        consistency::lock_pair(Language::Cc, &manifest, &lock),
        &mut out,
        &mut err,
    ));
    assert_eq!(stale_code, 1, "{err}");
    assert!(err.contains("stale sha256"), "{err}");
}

fn consistency(eco: Language, case: &str) -> i32 {
    let root = testdata_root();
    let man = root.join(eco_dir(eco)).join(case).join(manifest_name(eco));
    let lock = root.join(eco_dir(eco)).join(case).join(lock_name(eco));
    let mut out = String::new();
    let mut err = String::new();
    exit_code(cmd_consistency(eco, &man, &lock, &mut out, &mut err))
}

#[test]
fn consistency_cmd_error_paths() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    let mut out = String::new();
    let mut err = String::new();
    let result = cmd_consistency(
        Language::Rust,
        &dir.path().join("MISSING.toml"),
        &lock,
        &mut out,
        &mut err,
    );
    assert_eq!(
        result.expect_err("missing manifest").kind(),
        ErrorKind::Usage
    );
    assert!(err.contains("manifest missing"), "{err}");

    err.clear();
    dx_testing::write(&man, "not = [valid");
    dx_testing::write(
        &lock,
        "[[package]]\nname = \"anyhow\"\nversion = \"1.0.0\"\n",
    );
    let bad_manifest = cmd_consistency(Language::Rust, &man, &lock, &mut out, &mut err);
    assert_eq!(
        bad_manifest.expect_err("bad manifest").kind(),
        ErrorKind::Failure
    );
    assert!(err.contains("unreadable manifest"), "{err}");

    err.clear();
    dx_testing::write(&man, "[dependencies]\nanyhow = \"1\"\n");
    dx_testing::write(&lock, "[[package]");
    let bad_lock = cmd_consistency(Language::Rust, &man, &lock, &mut out, &mut err);
    assert_eq!(bad_lock.expect_err("bad lock").kind(), ErrorKind::Failure);
    assert!(err.contains("unreadable lock"), "{err}");
}

fn consistency_code(manifest: &Path, lock: &Path) -> i32 {
    let mut out = String::new();
    let mut err = String::new();
    exit_code(cmd_consistency(
        Language::Dart,
        manifest,
        lock,
        &mut out,
        &mut err,
    ))
}

#[test]
fn consistency_finds_renamed_crate() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(&man, RENAMED_MANIFEST);
    dx_testing::write(
        &lock,
        "[[package]]\nname = \"serde_json\"\nversion = \"1.0.100\"\n",
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
    dx_testing::write(
        &lock,
        "[[package]]\nname = \"serde_json\"\nversion = \"0.9.0\"\n",
    );
    err.clear();
    let stale_code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(stale_code, 1);
    assert!(err.contains("stale lock entry for 'json'"), "{err}");
}

#[test]
fn consistency_missing_entry_prefers_alt_names() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(
        &man,
        "[dependencies]\ndash-name = \"1\"\nunderscore_name = \"1\"\n",
    );
    dx_testing::write(
        &lock,
        "[[package]]\nname = \"other\"\nversion = \"9.9.9\"\n",
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("missing lock entry for 'dash-name'"), "{err}");
    assert!(
        err.contains("missing lock entry for 'underscore_name'"),
        "{err}"
    );
}

#[test]
fn consistency_passes_when_any_locked_version_matches() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(&man, "[dependencies]\nsyn = \"2\"\n");
    dx_testing::write(&lock, SYN_TWO_VERSIONS);
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
}

#[test]
fn consistency_stale_cc_sha_fails() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("cc_deps.toml"),
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nsha256 = \"aaa\"\nscope = \"prod\"\n",
    );
    dx_testing::write(
        &dir.path().join("cc_lock.json"),
        r#"{"packages": {"greet": {"version": "1.0.0", "sha256": "bbb"}}}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Cc,
        &dir.path().join("cc_deps.toml"),
        &dir.path().join("cc_lock.json"),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("stale sha256"), "{err}");
}

#[test]
fn consistency_stale_lists_all_locked_versions() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(&man, "[dependencies]\nsyn = \"3\"\n");
    dx_testing::write(&lock, SYN_TWO_VERSIONS);
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("lock has 1.0.109, 2.0.48"), "{err}");
}

#[test]
fn d_and_fortran_usage_patterns() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("a.d"),
        "import std.stdio, vibe.core;\nimport x = mir.ndslice;\n// import nope.a;\n",
    );
    dx_testing::write(&dir.path().join("test/t.d"), "import silly;\n");
    let names: Vec<String> = ["vibe-d", "mir-algorithm", "silly", "nope"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Dlang, dir.path(), &names).expect("usages");
    assert!(hits["vibe-d"].src);
    assert!(!hits["mir-algorithm"].src);
    assert!(hits["silly"].test && !hits["silly"].src);
    assert!(!hits["nope"].src);
    dx_testing::write(
        &dir.path().join("m.f90"),
        "USE Stdlib_Ascii\nuse, intrinsic :: iso_c_binding\nuse stdlibx\n",
    );
    let fortran_names: Vec<String> = ["stdlib", "iso-c-binding"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let fortran_hits = find_usages(Language::Fortran, dir.path(), &fortran_names).expect("usages");
    assert!(fortran_hits["stdlib"].src);
    assert!(fortran_hits["iso-c-binding"].src);
}

#[test]
fn d_fixture_reports_unused_and_missing() {
    assert_unused_and_missing(
        Language::Dlang,
        &["mir-algorithm"],
        &[("silly", "source/app.d", 5)],
    );
}

#[test]
fn d_manifest_reads_json_and_sdl() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let json = dir.path().join("dub.json");
    dx_testing::write(
        &json,
        r#"{"dependencies": {"vibe-d:http": "~>0.9.4", "a": {"version": ">=1.0.0 <2.0.0", "optional": true}, "b": {"path": "../b"}}}"#,
    );
    let deps = parse_d_manifest(&json).expect("json");
    assert_eq!(deps["vibe-d"].spec, "~>0.9.4");
    assert_eq!(deps["a"].spec, ">=1.0.0,<2.0.0");
    assert!(deps["a"].optional);
    assert_eq!(deps["b"].spec, "*");
    let sdl = dir.path().join("dub.sdl");
    dx_testing::write(
        &sdl,
        "name \"x\"\ndependency \"vibe-d\" version=\"~>0.9.4\"\ndependency \"c\" path=\"../c\" optional=true\n",
    );
    let sdl_deps = parse_d_manifest(&sdl).expect("sdl");
    assert_eq!(sdl_deps["vibe-d"].spec, "~>0.9.4");
    assert!(sdl_deps["c"].optional);
    assert_eq!(sdl_deps["c"].spec, "*");
    let lock = dir.path().join("dub.selections.json");
    dx_testing::write(
        &lock,
        r#"{"fileVersion": 1, "versions": {"vibe-d": "0.9.4", "b": {"path": "../b"}}}"#,
    );
    let pkgs = parse_d_lock(&lock).expect("lock");
    assert_eq!(pkgs["vibe-d"], "0.9.4");
    assert_eq!(pkgs["b"], "*");
}

#[test]
fn dart_fixture_reports_the_unused_and_the_missing_package() {
    let app = testdata_root().join("dart/app");
    let manifest = app.join("pubspec.yaml");
    let lock = app.join("pubspec.lock");
    let unused = find_unused(Language::Dart, &manifest, &app, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, vec!["intl"]);
    assert_eq!(unused[0].line, 9);
    let missing = find_missing(Language::Dart, &manifest, &lock, &app, &[]).expect("missing");
    let got: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(got, vec![("http_parser", "lib/app.dart", 3)]);
    assert_eq!(consistency_code(&manifest, &lock), 0);
}

#[test]
fn dart_ranges_and_any_are_settled() {
    assert!(satisfies_for(Language::Dart, "^1.2.0", "1.9.0"));
    assert!(!satisfies_for(Language::Dart, "^1.2.0", "2.0.0"));
    assert!(satisfies_for(Language::Dart, ">=1.0.0 <2.0.0", "1.5.0"));
    assert!(!satisfies_for(Language::Dart, ">=1.0.0 <2.0.0", "2.0.0"));
    assert!(satisfies_for(Language::Dart, "*", "3.0.0"));
}

#[test]
fn dep_keys_per_ecosystem() {
    use crate::dep_key::normalize_dep_key;
    for (eco, want) in [
        (Language::Python, "foo_bar_baz"),
        (Language::Rust, "foo-bar.baz"),
        (Language::Js, "foo-bar.baz"),
        (Language::Ts, "foo-bar.baz"),
        (Language::Go, "foo-bar.baz"),
        (Language::Java, "foo-bar.baz"),
        (Language::Kotlin, "foo-bar.baz"),
        (Language::Scala, "foo-bar.baz"),
        (Language::Csharp, "foo-bar.baz"),
        (Language::Fsharp, "foo-bar.baz"),
        (Language::Cc, "foo_bar.baz"),
        (Language::Ruby, "foo-bar.baz"),
        (Language::Dart, "foo-bar.baz"),
        (Language::Elixir, "foo-bar.baz"),
        (Language::Erlang, "foo-bar.baz"),
    ] {
        assert_eq!(normalize_dep_key(eco, "Foo-Bar.Baz"), want, "{eco:?}");
    }
}

#[test]
fn depcheck_errors_map_to_kinds() {
    let io = || IoError::other("io");
    for (error, kind) in [
        (
            DepcheckError::UnknownEcosystem("x".to_owned()),
            ErrorKind::Usage,
        ),
        (DepcheckError::ManifestIo(io()), ErrorKind::Infra),
        (DepcheckError::LockIo(io()), ErrorKind::Infra),
        (DepcheckError::LockParse("x".to_owned()), ErrorKind::Failure),
        (DepcheckError::CcEntry, ErrorKind::Failure),
    ] {
        assert_eq!(DxError::from(error).kind(), kind);
    }
}

#[test]
fn dotnet_lock_ignores_nested_constraints() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("paket.dependencies"),
        "source https://nuget.org/api/v2\nnuget xunit.v3 4.0.0\nnuget xunit.analyzers 2.0.0\n",
    );
    dx_testing::write(
        &dir.path().join("paket.lock"),
        "NUGET\n  remote: https://nuget.org/api/v2\n    xunit.analyzers (2.0)\n    xunit.v3 (4.0)\n      xunit.analyzers (>= 2.0)\n",
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Csharp,
        &dir.path().join("paket.dependencies"),
        &dir.path().join("paket.lock"),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
}

#[test]
fn dotnet_manifest_and_lock() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("paket.dependencies");
    dx_testing::write(
        &man,
        "source https://api.nuget.org/v3/index.json\nnuget Foo 1.0.0\ngroup Test\nnuget Bar 2.0.0\n",
    );
    let deps = parse_dotnet_manifest(&man).expect("parse");
    assert_eq!(deps["foo"].category, "prod");
    assert_eq!(deps["bar"].category, "dev");
    let lock = dir.path().join("paket.lock");
    dx_testing::write(&lock, "NUGET\n  remote: x\n    Foo (1.0.0)\n");
    let pkgs = parse_paren_lock(&lock).expect("parse");
    assert_eq!(pkgs["foo"], "1.0.0");
}

fn eco_dir(eco: Language) -> &'static str {
    match eco {
        Language::Rust => "rust",
        Language::Python => "python",
        Language::Js => "js",
        Language::Ts => "ts",
        Language::Go => "go",
        Language::Java => "java",
        Language::Kotlin => "kotlin",
        Language::Scala => "scala",
        Language::Csharp => "csharp",
        Language::Fsharp => "fsharp",
        Language::Cc => "cc",
        Language::Ruby => "ruby",
        Language::Perl => "perl",
        Language::Zig => "zig",
        Language::Julia => "julia",
        Language::Dart => "dart",
        Language::Php => "php",
        Language::Elixir => "elixir",
        Language::Erlang => "erlang",
        Language::Fortran => "fortran",
        Language::Dlang => "d",
        Language::Haskell => "haskell",
        Language::Swift => "swift",
        Language::Powershell => "powershell",
        Language::Lua => "lua",
        Language::Ocaml => "ocaml",
        Language::Ansible => "ansible",
    }
}

#[test]
fn ecosystem_parse_covers_every_name() {
    for (text, eco) in [
        ("rust", Language::Rust),
        ("python", Language::Python),
        ("js", Language::Js),
        ("ts", Language::Ts),
        ("go", Language::Go),
        ("java", Language::Java),
        ("kotlin", Language::Kotlin),
        ("scala", Language::Scala),
        ("csharp", Language::Csharp),
        ("fsharp", Language::Fsharp),
        ("cc", Language::Cc),
        ("ruby", Language::Ruby),
        ("perl", Language::Perl),
        ("zig", Language::Zig),
        ("julia", Language::Julia),
        ("dart", Language::Dart),
        ("php", Language::Php),
        ("elixir", Language::Elixir),
        ("erlang", Language::Erlang),
        ("fortran", Language::Fortran),
        ("d", Language::Dlang),
        ("haskell", Language::Haskell),
        ("swift", Language::Swift),
        ("powershell", Language::Powershell),
        ("lua", Language::Lua),
        ("ocaml", Language::Ocaml),
        ("ansible", Language::Ansible),
    ] {
        assert_eq!(Language::parse(text), Some(eco), "{text}");
    }
    assert_eq!(Language::parse("node"), None);
}

#[test]
fn elixir_manifest_reads_flags_and_skips_other_tuples() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let mix = dir.path().join("mix.exs");
    dx_testing::write(
        &mix,
        "def project, do: {:ok, 1}\ndefp deps do\n  [\n    {:a, \"~> 1.0\"},\n    {:b, \"~> 1.0 or ~> 2.0\", optional: true},\n    {:c, git: \"https://x\", only: :test}, # {:d, \"1\"}\n  ]\nend\n",
    );
    let deps = parse_elixir_manifest(&mix).expect("parse");
    assert_eq!(deps.keys().collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(deps["a"].spec, "~> 1.0");
    assert_eq!(deps["b"].spec, "*");
    assert!(deps["b"].optional);
    assert_eq!(deps["c"].category, "dev");
}

#[test]
fn elixir_reports_the_unused_and_the_missing_dep() {
    let (unused, missing) = unused_and_missing(Language::Elixir);
    assert_eq!(unused, ["telemetry"]);
    assert_eq!(missing, ["plug"]);
    assert_eq!(consistency(Language::Elixir, "mixed"), 0);
}

#[test]
fn erlang_manifest_reads_atoms_tuples_and_git_deps() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let config = dir.path().join("rebar.config");
    dx_testing::write(
        &config,
        "{deps, [a, {b, \"1.0.0\"}, {c, {git, \"https://x\", {tag, \"1\"}}}]}. % {deps, [z]}\n",
    );
    let deps = parse_erlang_manifest(&config).expect("parse");
    assert_eq!(deps.keys().collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(deps["b"].spec, "1.0.0");
    assert_eq!(deps["a"].spec, "*");
}

#[test]
fn erlang_reports_the_unused_and_the_missing_dep() {
    let (unused, missing) = unused_and_missing(Language::Erlang);
    assert_eq!(unused, ["hackney"]);
    assert_eq!(missing, ["ranch"]);
    assert_eq!(consistency(Language::Erlang, "mixed"), 0);
}

fn exit_code(result: Result<(), DxError>) -> i32 {
    result.err().map_or(0, |error| error.exit_code())
}

#[test]
fn find_usages_reads_only_source_suffixes() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("notes.txt"),
        "fn main() { codegen::run(); }\n",
    );
    let dep = ["codegen".to_owned()];
    let skipped = find_usages(Language::Rust, dir.path(), &dep).expect("usages");
    assert!(!skipped["codegen"].src && !skipped["codegen"].test);
    dx_testing::write(
        &dir.path().join("notes.rs"),
        "fn main() { codegen::run(); }\n",
    );
    let read = find_usages(Language::Rust, dir.path(), &dep).expect("usages");
    assert!(read["codegen"].src);
}

#[test]
fn find_usages_rust_and_python() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(&dir.path().join("src/lib.rs"), "use anyhow::Result;\n");
    dx_testing::write(&dir.path().join("src/main.py"), "import pytest\n");
    let rust_hits =
        find_usages(Language::Rust, dir.path(), &["anyhow".to_owned()]).expect("usages");
    assert!(rust_hits["anyhow"].src);
    let py_hits =
        find_usages(Language::Python, dir.path(), &["pytest".to_owned()]).expect("usages");
    assert!(py_hits["pytest"].src);
}

#[test]
fn find_usages_walks_odd_files() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(&dir.path().join("notes.txt"), "not a source\n");
    dx_testing::write(
        &dir.path().join("build.rs"),
        "fn main() { codegen::run(); }\n",
    );
    dx_testing::write(&dir.path().join("lib.rb"), "require 'rspec'\n");
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let odd = dir.path().join(OsStr::from_bytes(b"bad\xff"));
        if let Err(error) = fs::write(&odd, "fn odd() {}\n") {
            eprintln!("cannot create a non-UTF-8 file name: {error}");
        }
    }
    let rust_hits =
        find_usages(Language::Rust, dir.path(), &["codegen".to_owned()]).expect("usages");
    assert!(rust_hits["codegen"].build);
    let ruby_hits = find_usages(Language::Ruby, dir.path(), &["rspec".to_owned()]).expect("usages");
    assert!(ruby_hits["rspec"].src);
    let missing_root = dir.path().join("MISSING_DIR");
    let none = find_usages(Language::Rust, &missing_root, &["anyhow".to_owned()]).expect("empty");
    assert!(!none["anyhow"].src);
}

#[test]
fn fortran_fixture_reports_unused_and_missing() {
    assert_unused_and_missing(
        Language::Fortran,
        &["json-fortran"],
        &[("fftpack", "src/hello.f90", 3)],
    );
}

#[test]
fn fortran_manifest_reads_tables_and_versions() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let manifest = dir.path().join("fpm.toml");
    dx_testing::write(
        &manifest,
        "[dependencies]\nstdlib = \"0.5.0\"\nfpm-x = { git = \"https://x\", tag = \"v1\" }\n[dev-dependencies]\ntest-drive = { version = \"0.4.0\" }\n",
    );
    let deps = parse_fortran_manifest(&manifest).expect("parse");
    assert_eq!(deps["stdlib"].spec, "0.5.0");
    assert_eq!(deps["fpm-x"].spec, "*");
    assert_eq!(deps["test-drive"].category, "dev");
    assert_eq!(deps["test-drive"].spec, "0.4.0");
}

#[test]
fn go_lock_skips_degenerate_lines() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("go.sum");
    dx_testing::write(
        &lock,
        "# header\nexample.com/a v1.0.0 h1:abc=\n\nsolo-token\nexample.com/b v2.0.0 h1:def=\n",
    );
    let pkgs = parse_go_lock(&lock).expect("parse");
    assert_eq!(pkgs.len(), 2);
    assert_eq!(pkgs["example.com/a"], "v1.0.0");
    assert_eq!(pkgs["example.com/b"], "v2.0.0");
}

#[test]
fn go_lock_strips_go_mod_suffix() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("go.sum");
    dx_testing::write(
        &lock,
        "example.com/greet v1.0.0 h1:abc\nexample.com/greet v1.0.0/go.mod h1:def\n",
    );
    let pkgs = parse_go_lock(&lock).expect("parse");
    assert_eq!(pkgs["example.com/greet"], "v1.0.0");
    dx_testing::write(
        &lock,
        "example.com/greet v0.9.0/go.mod h1:a\nexample.com/greet v1.0.0 h1:abc\nexample.com/greet v1.0.0/go.mod h1:def\nexample.com/greet v1.10.0 h1:x\nexample.com/greet v1.9.0 h1:y\n",
    );
    let updated = parse_go_lock(&lock).expect("parse");
    assert_eq!(updated["example.com/greet"], "v1.10.0");
}

#[test]
fn go_manifest_comments_and_markers() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("go.mod");
    dx_testing::write(
        &man,
        "module example.com/x\n\n// plain comment\n\ngo 1.21\n\nrequire (\n\texample.com/plat v1.0.0 // platform\n\texample.com/tst v1.0.0 // test\n\texample.com/greet v1.0.0\n)\n",
    );
    let deps = parse_go_manifest(&man).expect("parse");
    assert!(deps["example.com/plat"].platform);
    assert_eq!(deps["example.com/tst"].category, "dev");
    assert_eq!(deps["example.com/greet"].category, "prod");
}

#[test]
fn go_manifest_covers_markers() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("go.mod");
    dx_testing::write(
        &man,
        "module example.com/hello\n\ngo 1.21\n\nrequire (\n\texample.com/greet v1.0.0\n\texample.com/dev v0.1.0 // depcheck:test\n\texample.com/opt v0.2.0 // optional\n)\n",
    );
    let deps = parse_go_manifest(&man).expect("parse");
    assert_eq!(deps["example.com/greet"].category, "prod");
    assert_eq!(deps["example.com/dev"].category, "dev");
    assert!(deps["example.com/opt"].optional);
}

#[test]
fn go_manifest_parse_failure_is_typed() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("go.mod");
    dx_testing::write(&man, "module example.com/x\n\nrequire (\n\tlone-entry\n)\n");
    let err = parse_go_manifest(&man).expect_err("malformed require block");
    assert!(err.to_string().contains("invalid go.mod"), "{err}");
}

#[test]
fn haskell_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("haskell/mixed");
    let manifest = base.join("hello.cabal");
    let lock = base.join("cabal.project.freeze");
    assert_eq!(consistency(Language::Haskell, "mixed"), 0);
    let unused = find_unused(Language::Haskell, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["aeson"]);
    let missing = find_missing(Language::Haskell, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("bytestring", "src/Hello.hs", 3)]);
}

#[test]
fn haskell_lock_reads_freeze_and_stack() {
    let root = testdata_root().join("haskell/mixed/cabal.project.freeze");
    let lock = parse_haskell_lock(&root).expect("parse");
    assert_eq!(lock["text"], "2.0.2");
    assert_eq!(lock["hspec"], "2.10.10");
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let stack = dir.path().join("stack.yaml.lock");
    dx_testing::write(
        &stack,
        "packages:\n- completed:\n    hackage: acme-widgets-1.2.3@sha256:abc,100\n    pantry-tree:\n      size: 1\n",
    );
    assert_eq!(
        parse_haskell_lock(&stack).expect("parse")["acme-widgets"],
        "1.2.3"
    );
}

#[test]
fn haskell_manifest_reads_components_and_ranges() {
    let root = testdata_root().join("haskell/mixed/hello.cabal");
    let deps = parse_haskell_manifest(&root).expect("parse");
    assert!(!deps.contains_key("base") && !deps.contains_key("hello"));
    assert_eq!(deps["aeson"].spec, "~2.1");
    assert_eq!(deps["containers"].spec, ">=0.6, <0.7");
    assert_eq!(deps["text"].spec, "~2.0");
    assert_eq!(deps["containers"].category, "prod");
    assert_eq!(deps["hspec"].category, "dev");
}

#[test]
fn haskell_usage_covers_import_forms() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("A.hs"),
        "import qualified Data.Text.IO as T\n",
    );
    dx_testing::write(&dir.path().join("B.hs"), "import Data.Map (Map)\n");
    dx_testing::write(
        &dir.path().join("C.hs"),
        "import \"acme-widgets\" Acme.Widgets\n",
    );
    dx_testing::write(&dir.path().join("test/D.hs"), "import Test.Hspec\n");
    dx_testing::write(
        &dir.path().join("E.hs"),
        "import Data.TextFoo\n-- import Data.Set\n",
    );
    let names: Vec<String> = ["text", "containers", "acme-widgets", "hspec"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Haskell, dir.path(), &names).expect("usages");
    assert!(hits["text"].src && hits["containers"].src && hits["acme-widgets"].src);
    assert!(hits["hspec"].test && !hits["hspec"].src);
    assert!(is_test_file(Language::Haskell, Path::new("test/Spec.hs")));
}

fn hits(eco: Language, rel: &str, text: &str, dep: &str) -> bool {
    let usage = usage_of(eco, &[(rel, text)], dep);
    usage.src || usage.test || usage.build
}

fn js_consistency(dir: &Path) -> (i32, String, String) {
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Js,
        &dir.join("package.json"),
        &dir.join("pnpm-lock.yaml"),
        &mut out,
        &mut err,
    ));
    (code, out, err)
}

#[test]
fn js_consistency_checks_concrete_dependency_also_declared_as_peer() {
    for manifest in [
        r#"{"dependencies":{"react":"^18.0.0"},"peerDependencies":{"react":">=16"}}"#,
        r#"{"peerDependencies":{"react":">=16"},"dependencies":{"react":"^18.0.0"}}"#,
        r#"{"devDependencies":{"react":"^18.0.0"},"peerDependencies":{"react":">=16"}}"#,
    ] {
        let missing = js_fixture(
            manifest,
            &[("other", "1.0.0")],
            "import { createElement } from 'react';\nexport const x = createElement;\n",
        );
        let (code, _, err) = js_consistency(missing.path());
        assert_eq!(code, 1, "{manifest}: {err}");
        assert!(err.contains("react"), "{err}");

        let stale = js_fixture(
            manifest,
            &[("react", "17.0.0")],
            "import { createElement } from 'react';\nexport const x = createElement;\n",
        );
        assert_eq!(js_consistency(stale.path()).0, 1, "{manifest}");

        let ok = js_fixture(
            manifest,
            &[("react", "18.2.0")],
            "import { createElement } from 'react';\nexport const x = createElement;\n",
        );
        assert_eq!(js_consistency(ok.path()).0, 0, "{manifest}");
    }
}

#[test]
fn js_consistency_conflicting_and_malformed_manifests_error() {
    let conflict = js_fixture(
        r#"{"dependencies":{"react":"^18.0.0"},"devDependencies":{"react":"^17.0.0"}}"#,
        &[("react", "18.2.0")],
        "",
    );
    assert_eq!(js_consistency(conflict.path()).0, 1);
    let malformed = js_fixture(r#"{"dependencies":{"react":1}}"#, &[], "");
    assert_eq!(js_consistency(malformed.path()).0, 1);
}

#[test]
fn js_consistency_peer_only_is_not_checked() {
    let dir = js_fixture(
        r#"{"peerDependencies":{"react":">=16"}}"#,
        &[("other", "1.0.0")],
        "",
    );
    assert_eq!(js_consistency(dir.path()).0, 0);
}

fn js_fixture(
    manifest: &str,
    lock_pkgs: &[(&str, &str)],
    source: &str,
) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(&dir.path().join("package.json"), manifest);
    let data: serde_json::Value = serde_json::from_str(manifest).unwrap_or_default();
    let mut lock = String::from("lockfileVersion: '9.0'\n\nimporters:\n  .:\n    dependencies:\n");
    for field in ["dependencies", "devDependencies", "optionalDependencies"] {
        let Some(map) = data.get(field).and_then(serde_json::Value::as_object) else {
            continue;
        };
        for (name, value) in map {
            let Some(spec) = value.as_str() else { continue };
            if let Some(&(_, ver)) = lock_pkgs.iter().find(|&&(n, _)| n == name) {
                write!(
                    lock,
                    "      '{name}':\n        specifier: '{spec}'\n        version: {ver}\n"
                )
                .expect("format");
            }
        }
    }
    lock.push_str("\npackages:\n");
    for &(name, ver) in lock_pkgs {
        write!(
            lock,
            "  '{name}@{ver}':\n    resolution: {{integrity: sha512-x}}\n"
        )
        .expect("format");
    }
    dx_testing::write(&dir.path().join("pnpm-lock.yaml"), &lock);
    dx_testing::write(&dir.path().join("src/index.js"), source);
    dir
}

#[test]
fn js_manifest_concrete_dependency_survives_matching_peer() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("package.json");
    for text in [
        r#"{"dependencies":{"react":"^18.0.0"},"peerDependencies":{"react":">=16"}}"#,
        r#"{"peerDependencies":{"react":">=16"},"dependencies":{"react":"^18.0.0"}}"#,
    ] {
        dx_testing::write(&man, text);
        let deps = parse_js_manifest(&man).expect("parse");
        assert_eq!(deps["react"].spec, "^18.0.0");
        assert_eq!(deps["react"].category, "prod");
        assert!(!deps["react"].peer);
    }
    dx_testing::write(
        &man,
        r#"{"peerDependencies":{"react":">=16"},"devDependencies":{"react":"^18.0.0"}}"#,
    );
    let deps = parse_js_manifest(&man).expect("parse");
    assert_eq!(deps["react"].category, "dev");
    assert!(!deps["react"].peer);
}

#[test]
fn js_manifest_conflicting_concrete_requirements_fail() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("package.json");
    dx_testing::write(
        &man,
        r#"{"dependencies":{"react":"^18.0.0"},"devDependencies":{"react":"^17.0.0"}}"#,
    );
    let err = parse_js_manifest(&man).expect_err("conflict");
    assert!(err.to_string().contains("conflicting"), "{err}");

    dx_testing::write(
        &man,
        r#"{"dependencies":{"react":"^18.0.0"},"devDependencies":{"react":"^18.0.0"}}"#,
    );
    let deps = parse_js_manifest(&man).expect("same spec merges");
    assert_eq!(deps["react"].category, "prod");
}

#[test]
fn js_manifest_marks_peer_and_optional() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("package.json");
    dx_testing::write(
        &man,
        r#"{"dependencies": {"jest": "30.2.0"}, "devDependencies": {"dev": "1"}, "optionalDependencies": {"opt": "1"}, "peerDependencies": {"peer": "1"}}"#,
    );
    let deps = parse_js_manifest(&man).expect("parse");
    assert_eq!(deps["jest"].category, "prod");
    assert_eq!(deps["dev"].category, "dev");
    assert!(deps["opt"].optional);
    assert!(deps["peer"].peer);
}

#[test]
fn js_manifest_peer_only_stays_peer() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("package.json");
    dx_testing::write(
        &man,
        r#"{"peerDependencies":{"react":">=16","opt":"1"},"peerDependenciesMeta":{"opt":{"optional":true}}}"#,
    );
    let deps = parse_js_manifest(&man).expect("parse");
    assert!(deps["react"].peer);
    assert!(deps["opt"].peer);
}

#[test]
fn js_manifest_rejects_malformed_values() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("package.json");
    for text in [
        r#"{"dependencies":{"react":18}}"#,
        r#"{"peerDependencies":{"react":null}}"#,
        r#"{"devDependencies":["react"]}"#,
        r#"{"peerDependencies":"react"}"#,
    ] {
        dx_testing::write(&man, text);
        assert!(parse_js_manifest(&man).is_err(), "{text}");
    }
}

fn js_usage(dir: &Path) -> (i32, String) {
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_usage(
        Language::Js,
        &dir.join("package.json"),
        dir,
        &mut out,
        &mut err,
    ));
    (code, err)
}

#[test]
fn js_usage_requires_concrete_dependency_also_declared_as_peer() {
    let manifest = r#"{"dependencies":{"react":"^18.0.0"},"peerDependencies":{"react":">=16"}}"#;
    let unused = js_fixture(manifest, &[("react", "18.2.0")], "export const x = 1;\n");
    let (code, err) = js_usage(unused.path());
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("react"), "{err}");

    let used = js_fixture(
        manifest,
        &[("react", "18.2.0")],
        "import { createElement } from 'react';\nexport const x = createElement;\n",
    );
    assert_eq!(js_usage(used.path()).0, 0);

    let peer_only = js_fixture(
        r#"{"peerDependencies":{"react":">=16"}}"#,
        &[],
        "export const x = 1;\n",
    );
    assert_eq!(js_usage(peer_only.path()).0, 0);
}

#[test]
fn julia_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("julia/mixed");
    let manifest = base.join("Project.toml");
    let lock = base.join("Manifest.toml");
    assert_eq!(consistency(Language::Julia, "mixed"), 0);
    let unused = find_unused(Language::Julia, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["CSV"]);
    let missing = find_missing(Language::Julia, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("Known", "src/Hello.jl", 3)]);
}

#[test]
fn julia_lock_reads_both_manifest_formats() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let v2 = dir.path().join("v2.toml");
    dx_testing::write(
        &v2,
        "manifest_format = \"2.0\"\n[[deps.A]]\nversion = \"1.2.3\"\n[[deps.Dates]]\nuuid = \"x\"\n",
    );
    let v1 = dir.path().join("v1.toml");
    dx_testing::write(&v1, "[[A]]\nversion = \"1.2.3\"\n");
    for lock in [&v2, &v1] {
        let versions = parse_julia_lock(lock).expect("parse");
        assert_eq!(versions["A"], "1.2.3");
    }
    assert_eq!(parse_julia_lock(&v2).expect("parse")["Dates"], "stdlib");
}

#[test]
fn julia_manifest_reads_deps_extras_and_weakdeps() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let project = dir.path().join("Project.toml");
    dx_testing::write(
        &project,
        "name = \"P\"\n[deps]\nA = \"1\"\n[weakdeps]\nW = \"2\"\n[extras]\nTest = \"3\"\n[targets]\ntest = [\"Test\"]\n",
    );
    let deps = parse_julia_manifest(&project).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["A", "Test", "W"]);
    assert_eq!(deps["A"].category, "prod");
    assert!(deps["W"].optional);
    assert_eq!(deps["Test"].category, "dev");
}

#[test]
fn julia_usage_covers_using_import_and_lists() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("a.jl"),
        "using A, B\nimport C: x\nusing D.Sub\nimport EE\n",
    );
    dx_testing::write(&dir.path().join("test/runtests.jl"), "using T\n");
    let names: Vec<String> = ["A", "B", "C", "D", "E", "T"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Julia, dir.path(), &names).expect("usages");
    for name in ["A", "B", "C", "D"] {
        assert!(hits[name].src, "{name}");
    }
    assert!(!hits["E"].src);
    assert!(hits["T"].test && !hits["T"].src);
}

#[test]
fn jvm_manifest_and_lock() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("jvm_deps.toml");
    dx_testing::write(
        &man,
        "[[dep]]\ngroup = \"example\"\nartifact = \"greet\"\nversion = \"1.0.0\"\nscope = \"compile\"\n",
    );
    let deps = parse_jvm_manifest(&man).expect("parse");
    assert_eq!(deps["example:greet"].category, "prod");
    let lock = dir.path().join("maven_install.json");
    dx_testing::write(
        &lock,
        r#"{"artifacts": {"example:greet": {"version": "1.0.0"}}}"#,
    );
    let pkgs = parse_jvm_lock(&lock).expect("parse");
    assert_eq!(pkgs["example:greet"], "1.0.0");
}

fn lock_name(eco: Language) -> &'static str {
    match eco {
        Language::Rust => "Cargo.lock",
        Language::Python => "uv.lock",
        Language::Js | Language::Ts => "pnpm-lock.yaml",
        Language::Go => "go.sum",
        Language::Java | Language::Kotlin | Language::Scala => "maven_install.json",
        Language::Csharp | Language::Fsharp => "paket.lock",
        Language::Cc => "cc_lock.json",
        Language::Ruby => "Gemfile.lock",
        Language::Perl => "cpanfile.snapshot",
        Language::Zig => "zig.lock.json",
        Language::Julia => "Manifest.toml",
        Language::Dart => "pubspec.lock",
        Language::Php => "composer.lock",
        Language::Elixir | Language::Erlang => "hex.lock.json",
        Language::Fortran => "fpm.lock.json",
        Language::Lua => "luarocks.lock.json",
        Language::Dlang => "dub.selections.json",
        Language::Haskell => "cabal.project.freeze",
        Language::Swift => "Package.resolved",
        Language::Powershell => "powershell.lock.json",
        Language::Ocaml => "opam.locked",
        Language::Ansible => "ansible.lock.json",
    }
}

#[test]
fn locks_all_clean_passes() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let code = locks_case(dir.path(), false);
    assert_eq!(code, 0);
}

fn locks_case(dir: &Path, stale_cargo: bool) -> i32 {
    write_workspace_locks(dir, stale_cargo);
    let owned = [
        dir.join("Cargo.toml"),
        dir.join("Cargo.lock"),
        dir.join("pyproject.toml"),
        dir.join("uv.lock"),
        dir.join("package.json"),
        dir.join("pnpm-lock.yaml"),
        dir.join("go.mod"),
        dir.join("go.sum"),
        dir.join("MODULE.bazel"),
        dir.join("maven_install.json"),
        dir.join("paket.dependencies"),
        dir.join("paket.lock"),
        dir.join("Gemfile"),
        dir.join("Gemfile.lock"),
    ]
    .into_iter()
    .collect::<Vec<_>>();
    let locks = WorkspaceLocks {
        cargo_lock: &owned[1],
        cargo_manifest: &owned[0],
        go_lock: &owned[7],
        go_manifest: &owned[6],
        maven_artifacts: &owned[8],
        maven_lock: &owned[9],
        paket_lock: &owned[11],
        paket_manifest: &owned[10],
        pnpm_lock: &owned[5],
        pnpm_manifest: &owned[4],
        ruby_lock: &owned[13],
        ruby_manifest: &owned[12],
        uv_lock: &owned[3],
        uv_manifest: &owned[2],
    };
    let mut out = String::new();
    let mut err = String::new();
    exit_code(cmd_locks(&locks, &mut out, &mut err))
}

#[test]
fn locks_cmd_error_paths() {
    for (case, kind) in [
        ("cargo_manifest_missing", ErrorKind::Usage),
        ("cargo_manifest_bad", ErrorKind::Failure),
        ("cargo_lock_bad", ErrorKind::Failure),
        ("maven_artifacts_missing", ErrorKind::Usage),
        ("maven_lock_missing", ErrorKind::Usage),
        ("maven_artifacts_empty", ErrorKind::Failure),
        ("maven_lock_bad", ErrorKind::Failure),
    ] {
        let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
        write_workspace_locks(dir.path(), false);
        let mut paths = workspace_paths(dir.path());
        match case {
            "cargo_manifest_missing" => paths[0] = dir.path().join("MISSING.toml"),
            "cargo_manifest_bad" => dx_testing::write(&paths[0], "not = [valid"),
            "cargo_lock_bad" => dx_testing::write(&paths[1], "[[package]"),
            "maven_artifacts_missing" => paths[8] = dir.path().join("MISSING.bazel"),
            "maven_lock_missing" => paths[9] = dir.path().join("MISSING.json"),
            "maven_artifacts_empty" => dx_testing::write(&paths[8], MODULE_EMPTY),
            "maven_lock_bad" => dx_testing::write(&paths[9], "{not json"),
            _ => {}
        }
        let locks = locks_from(&paths);
        let mut out = String::new();
        let mut err = String::new();
        let error = cmd_locks(&locks, &mut out, &mut err).expect_err(case);
        assert_eq!(error.kind(), kind, "{case}: {err}");
    }
}

fn locks_from(paths: &[PathBuf; 14]) -> WorkspaceLocks<'_> {
    WorkspaceLocks {
        cargo_lock: &paths[1],
        cargo_manifest: &paths[0],
        go_lock: &paths[7],
        go_manifest: &paths[6],
        maven_artifacts: &paths[8],
        maven_lock: &paths[9],
        paket_lock: &paths[11],
        paket_manifest: &paths[10],
        pnpm_lock: &paths[5],
        pnpm_manifest: &paths[4],
        ruby_lock: &paths[13],
        ruby_manifest: &paths[12],
        uv_lock: &paths[3],
        uv_manifest: &paths[2],
    }
}

#[test]
fn locks_missing_file_is_actionable() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    write_workspace_locks(dir.path(), false);
    let missing = dir.path().join("MISSING.lock");
    let uv_manifest = dir.path().join("pyproject.toml");
    let uv_lock = dir.path().join("uv.lock");
    let pnpm_manifest = dir.path().join("package.json");
    let pnpm_lock = dir.path().join("pnpm-lock.yaml");
    let go_manifest = dir.path().join("go.mod");
    let go_lock = dir.path().join("go.sum");
    let maven_artifacts = dir.path().join("MODULE.bazel");
    let maven_lock = dir.path().join("maven_install.json");
    let paket_manifest = dir.path().join("paket.dependencies");
    let paket_lock = dir.path().join("paket.lock");
    let ruby_manifest = dir.path().join("Gemfile");
    let ruby_lock = dir.path().join("Gemfile.lock");
    let cargo_manifest = dir.path().join("Cargo.toml");
    let locks = WorkspaceLocks {
        cargo_lock: &missing,
        cargo_manifest: &cargo_manifest,
        go_lock: &go_lock,
        go_manifest: &go_manifest,
        maven_artifacts: &maven_artifacts,
        maven_lock: &maven_lock,
        paket_lock: &paket_lock,
        paket_manifest: &paket_manifest,
        pnpm_lock: &pnpm_lock,
        pnpm_manifest: &pnpm_manifest,
        ruby_lock: &ruby_lock,
        ruby_manifest: &ruby_manifest,
        uv_lock: &uv_lock,
        uv_manifest: &uv_manifest,
    };
    let mut out = String::new();
    let mut err = String::new();
    assert_eq!(exit_code(cmd_locks(&locks, &mut out, &mut err)), 2);
    assert!(err.contains("lock missing"));
}

#[test]
fn locks_stale_dialect_fails() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let code = locks_case(dir.path(), true);
    assert_eq!(code, 1);
}

#[test]
fn lua_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("lua/mixed");
    let manifest = base.join("mixed-1.0-1.rockspec");
    let lock = base.join("luarocks.lock.json");
    assert_eq!(consistency(Language::Lua, "mixed"), 0);
    let unused = find_unused(Language::Lua, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["penlight"]);
    let missing = find_missing(Language::Lua, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("lpeg", "src/mixed.lua", 3)]);
}

#[test]
fn lua_lock_drops_the_rock_revision() {
    let lock =
        parse_lua_lock(&testdata_root().join("lua/mixed/luarocks.lock.json")).expect("parse");
    assert_eq!(lock["luasocket"], "3.1.0");
    assert_eq!(lock["lua-cjson"], "2.1.0");
}

#[test]
fn lua_manifest_reads_tables_and_skips_lua() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let rockspec = dir.path().join("a-1.0-1.rockspec");
    dx_testing::write(
        &rockspec,
        "package = \"a\"\ndependencies = {\n  \"lua >= 5.1\", -- interpreter\n  \"luasocket >= 3.0, < 4\",\n  'penlight',\n}\nbuild_dependencies = { \"luarocks-build-rust-mlua\" }\ntest_dependencies = { \"busted\" }\n",
    );
    let deps = parse_lua_manifest(&rockspec).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "busted",
            "luarocks-build-rust-mlua",
            "luasocket",
            "penlight"
        ]
    );
    assert_eq!(deps["luasocket"].spec, ">= 3.0, < 4");
    assert_eq!(deps["penlight"].spec, "*");
    assert_eq!(deps["busted"].category, "dev");
    assert_eq!(deps["luarocks-build-rust-mlua"].category, "build");
}

#[test]
fn lua_usage_covers_require_forms() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("a.lua"),
        "local s = require(\"socket.http\")\n",
    );
    dx_testing::write(&dir.path().join("b.lua"), "local c = require 'cjson'\n");
    dx_testing::write(&dir.path().join("spec/c_spec.lua"), "require(\"busted\")\n");
    dx_testing::write(
        &dir.path().join("d.lua"),
        "-- x\nlocal z = require(\"socketx\")\n",
    );
    let names: Vec<String> = ["luasocket", "lua-cjson", "busted", "other"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Lua, dir.path(), &names).expect("usages");
    assert!(hits["luasocket"].src);
    assert!(hits["lua-cjson"].src);
    assert!(hits["busted"].test && !hits["busted"].src);
    assert!(!hits["other"].src);
}

fn manifest_name(eco: Language) -> &'static str {
    match eco {
        Language::Rust => "Cargo.toml",
        Language::Python => "pyproject.toml",
        Language::Js | Language::Ts => "package.json",
        Language::Go => "go.mod",
        Language::Java | Language::Kotlin | Language::Scala => "jvm_deps.toml",
        Language::Csharp | Language::Fsharp => "paket.dependencies",
        Language::Cc => "cc_deps.toml",
        Language::Lua => "mixed-1.0-1.rockspec",
        Language::Ruby => "Gemfile",
        Language::Perl => "cpanfile",
        Language::Zig => "build.zig.zon",
        Language::Julia => "Project.toml",
        Language::Dart => "pubspec.yaml",
        Language::Php => "composer.json",
        Language::Elixir => "mix.exs",
        Language::Erlang => "rebar.config",
        Language::Fortran => "fpm.toml",
        Language::Dlang => "dub.json",
        Language::Haskell => "hello.cabal",
        Language::Swift => "Package.swift",
        Language::Powershell => "Hello.psd1",
        Language::Ocaml => "project.opam",
        Language::Ansible => "requirements.yml",
    }
}

#[test]
fn maven_artifacts_list_parses_a_version_catalog() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let catalog = dir.path().join("libs.versions.toml");
    dx_testing::write(
        &catalog,
        "[versions]\njupiter = \"6.1.3\"\n\n[libraries]\njunit = { module = \"junit:junit\", version = \"4.13.2\" }\napi = { group = \"org.junit.jupiter\", name = \"junit-jupiter-api\", version.ref = \"jupiter\" }\njmh = \"org.openjdk.jmh:jmh-core:1.37\"\n",
    );
    let deps = parse_maven_artifacts_list(&catalog).expect("coords");
    assert_eq!(deps.len(), 3);
    assert_eq!(deps["junit:junit"].spec, "4.13.2");
    assert_eq!(deps["org.junit.jupiter:junit-jupiter-api"].spec, "6.1.3");
    assert_eq!(deps["org.openjdk.jmh:jmh-core"].spec, "1.37");
}

#[test]
fn maven_artifacts_list_parses_coordinates() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("MODULE.bazel"),
        "bazel_dep(name = \"a:b:c\")\nmaven.install(\n    name = \"other\",\n    artifacts = [\"x:y:1\"],\n    lock_file = \"//other:lock.json\",\n)\nmaven.install(\n    artifacts = [\n        \"junit:junit:4.13.2\",\n        \"org.junit.jupiter:junit-jupiter-api:6.1.3\",\n    ],\n    lock_file = \"//third_party/jvm:maven_install.json\",\n    repositories = [\"https://r.example/maven2\"],\n)\n",
    );
    let deps = parse_maven_artifacts_list(&dir.path().join("MODULE.bazel")).expect("coords");
    assert_eq!(deps.len(), 2);
    assert_eq!(deps["junit:junit"].spec, "4.13.2");
    assert_eq!(deps["org.junit.jupiter:junit-jupiter-api"].spec, "6.1.3");
}

#[test]
fn maven_artifacts_list_rejects_a_catalog_without_libraries() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let catalog = dir.path().join("libs.versions.toml");
    dx_testing::write(&catalog, "[versions]\njunit = \"4.13.2\"\n");
    let error = parse_maven_artifacts_list(&catalog).expect_err("no libraries");
    assert!(
        error.to_string().contains("no maven coordinates"),
        "{error}"
    );
}

#[test]
fn maven_artifacts_list_rejects_empty() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(&dir.path().join("MODULE.bazel"), MODULE_EMPTY);
    let _error = parse_maven_artifacts_list(&dir.path().join("MODULE.bazel")).unwrap_err();
}

#[test]
fn maven_artifacts_list_rejects_missing_install() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("MODULE.bazel"),
        "bazel_dep(name = \"x\")\n",
    );
    let _error = parse_maven_artifacts_list(&dir.path().join("MODULE.bazel")).unwrap_err();
}

#[test]
fn non_semver_ecosystems_keep_their_own_grammar() {
    for eco in [
        Language::Java,
        Language::Kotlin,
        Language::Scala,
        Language::Csharp,
        Language::Fsharp,
        Language::Cc,
        Language::Ruby,
    ] {
        let name = eco.name();
        assert!(!eco.uses_semver_grammar(), "{name}");
        assert!(!satisfies_for(eco, "^1.2.3", "1.9.0"), "{name}");
        assert!(satisfies_for(eco, "1.0.0", "1.0.0"), "{name}");
        assert!(!satisfies_for(eco, "1.0.0", "1.0.1"), "{name}");
    }
    assert!(!Language::Python.uses_semver_grammar());
    assert!(satisfies_for(Language::Python, ">=8", "8.4.0"));
    assert!(!satisfies_for(Language::Python, ">=8", "7.0.0"));
}

#[test]
fn non_semver_grammar_fallback_arms() {
    assert!(versions_equal("x", "x"));
    assert!(!versions_equal("x", "y"));
    assert!(satisfies_non_semver("~1", "1.0.0"));
    assert!(satisfies_non_semver("~1.x", "1.x"));
    assert!(satisfies_non_semver("<=2.0.0", "1.0.0"));
    assert!(!satisfies_non_semver("<=1.0.0", "2.0.0"));
    assert!(satisfies_non_semver("foo", "foo"));
    assert!(!satisfies_non_semver("foo", "bar"));
}

#[test]
fn non_semver_grammar_reads_four_parts_and_release_flavors() {
    assert!(satisfies_non_semver("~> 7.0.8", "7.0.8.1"));
    assert!(!satisfies_non_semver("~> 7.0.8", "7.1.0"));
    assert!(satisfies_non_semver(">= 1.2.3.4", "1.2.3.5"));
    assert!(!satisfies_non_semver(">= 1.2.3.4", "1.2.3"));
    assert!(satisfies_non_semver(">= 5.6", "5.6.15.Final"));
    assert!(!satisfies_non_semver(">= 8.4", "8.4.0rc1"));
    assert!(!satisfies_non_semver(">= 1.0.0-beta", "1.0.0-alpha"));
    assert!(satisfies_non_semver(">= 1.0.0-alpha", "1.0.0-beta"));
}

#[test]
fn non_semver_grammar_reads_suffixes_semver_rejects() {
    assert!(!satisfies_non_semver(">= 1.2.3-1", "1.2.3"));
    assert!(satisfies_non_semver("~> 1.2", "1.9.0_1"));
    assert!(satisfies_non_semver(">= 1.0", "1.2.3_beta"));
    assert!(satisfies_non_semver(">= 1.x", "1.5.0"));
    assert!(satisfies_non_semver("< 2.*", "1.5.0"));
    assert!(!satisfies_non_semver("1.8.0_292", "1.9.0"));
    assert!(satisfies_non_semver("1.8.0_292", "1.8.0_292"));
    assert!(!satisfies_non_semver("2.0.0_1", "2.5.0"));
    assert!(!satisfies_non_semver("1.0.0-rc.01", "1.5.0"));
}

#[test]
fn non_semver_grammar_settles_caret_and_exact() {
    assert!(satisfies_non_semver("1", "1.0.0"));
    assert!(!satisfies_non_semver("^1.2.3", "1.9.0"));
    assert!(satisfies_non_semver("^1", "1.9.0"));
    assert!(!satisfies_non_semver("1", "0.9.0"));
    assert!(satisfies_non_semver("*", "9.9.9"));
    assert!(satisfies_non_semver("", "1.0.0"));
    assert!(satisfies_non_semver("==1.0.0", "1.0.0"));
    assert!(!satisfies_non_semver("==1.0.0", "1.0.1"));
    assert!(satisfies_non_semver("=1.0.0", "1.0.0"));
    assert!(satisfies_non_semver("30.2.0", "30.2.0"));
    assert!(!satisfies_non_semver("30.2.0", "30.3.0"));
}

#[test]
fn non_semver_grammar_settles_tilde_and_range() {
    assert!(satisfies_non_semver("~1.2.3", "1.2.9"));
    assert!(!satisfies_non_semver("~1.2.3", "1.3.0"));
    assert!(satisfies_non_semver(">=7", "8.0.0"));
    assert!(!satisfies_non_semver(">=7", "6.0.0"));
    assert!(satisfies_non_semver("v1.2.3", "1.2.3"));
    assert!(satisfies_non_semver("1.2.3", "v1.2.3"));
}

#[test]
fn non_semver_pessimistic_padding_and_prerelease() {
    assert!(satisfies_non_semver("~> 7.0", "7.1.3"), "~> 7.0 7.1.3");
    assert!(!satisfies_non_semver("~> 7.0", "8.0.0"), "~> 7.0 8.0.0");
    assert!(satisfies_non_semver("~> 7.1.3", "7.1.3"), "~> 7.1.3 7.1.3");
    assert!(!satisfies_non_semver("~> 7.1.3", "7.2.0"), "~> 7.1.3 7.2.0");
    assert!(!satisfies_non_semver("~> 7.1.3", "7.1.2"), "~> 7.1.3 7.1.2");
    assert!(!satisfies_non_semver("~1.2.3", "1.2.0"), "~1.2.3 1.2.0");
    assert!(satisfies_non_semver("~1.2.3", "1.2.9"), "~1.2.3 1.2.9");
    assert!(satisfies_non_semver(">=1.2.0", "1.2"), ">=1.2.0 1.2");
    assert!(satisfies_non_semver("<=1.2", "1.2.0"), "<=1.2 1.2.0");
    assert!(
        !satisfies_non_semver(">=2.0.0", "2.0.0-beta"),
        ">=2.0.0 2.0.0-beta"
    );
    assert!(
        !satisfies_non_semver(">=2.0.0", "2.0.0.rc1"),
        ">=2.0.0 2.0.0.rc1"
    );
    assert!(
        satisfies_non_semver(">=33.0.0", "33.0.0-jre"),
        ">=33.0.0 33.0.0-jre"
    );
    assert!(
        !satisfies_non_semver(">= 1.2.0, < 2.0", "2.1.0"),
        ">= 1.2.0, < 2.0 2.1.0"
    );
    assert!(
        satisfies_non_semver(">= 1.2.0, < 2.0", "1.5.0"),
        ">= 1.2.0, < 2.0 1.5.0"
    );
    assert!(!satisfies_non_semver(">1.0", "1.0.0"), ">1.0 1.0.0");
    assert!(satisfies_non_semver(">1.0", "1.0.1"), ">1.0 1.0.1");
    assert!(satisfies_non_semver("~> 7", "7.9"), "~> 7 7.9");
    assert!(satisfies_non_semver("~foo", "foo"), "~foo foo");
    assert!(!satisfies_non_semver(">=foo", "1.0"), ">=foo 1.0");
    assert!(!satisfies_non_semver(">=1.0", "weird"), ">=1.0 weird");
    assert!(!satisfies_non_semver("!=1.0", "1.0"), "!=1.0 1.0");
    assert!(
        satisfies_non_semver(">=2.0.0-beta", "2.0.0-beta"),
        ">=2.0.0-beta 2.0.0-beta"
    );
    assert!(satisfies_for(Language::Ruby, "~> 3.13", "3.13.0"));
}

#[test]
fn normalizes_match_python() {
    assert_eq!(normalize_py("Foo-Bar.Baz"), "foo_bar_baz");
    assert_eq!(normalize_lower("Foo-Bar"), "foo-bar");
    assert_eq!(normalize_snake("Foo-Bar"), "foo_bar");
    assert_eq!(normalize_lower("Example.COM/Foo"), "example.com/foo");
    assert_eq!(normalize_lower("Group:Artifact"), "group:artifact");
    assert_eq!(normalize_lower("Newtonsoft.Json"), "newtonsoft.json");
}

#[test]
fn ocaml_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("ocaml/mixed");
    let manifest = base.join("project.opam");
    let lock = base.join("opam.locked");
    assert_eq!(consistency(Language::Ocaml, "mixed"), 0);
    let unused = find_unused(Language::Ocaml, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["cmdliner"]);
    let missing = find_missing(Language::Ocaml, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("yojson", "bin/dune", 3)]);
}

#[test]
fn ocaml_manifest_reads_filters_and_skips_tools() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let opam = dir.path().join("x.opam");
    dx_testing::write(
        &opam,
        "depends: [\n  \"ocaml\" {>= \"4.14\"}\n  \"dune\"\n  \"lwt\" {>= \"5.6\" & < \"6.0\"}\n  \"alcotest\" {with-test}\n  # \"gone\"\n  \"cppo\" {build}\n]\ndepopts: [\"yojson\"]\n",
    );
    let deps = parse_ocaml_manifest(&opam).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["alcotest", "cppo", "lwt", "yojson"]);
    assert_eq!(deps["lwt"].spec, ">= 5.6, < 6.0");
    assert_eq!(deps["alcotest"].category, "dev");
    assert_eq!(deps["cppo"].category, "build");
    assert!(deps["yojson"].optional);
}

#[test]
fn ocaml_usage_reads_libraries_and_pps() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("a/dune"),
        "(library\n (name a)\n (libraries base lwt.unix)\n (preprocess (pps ppx_deriving.show)))\n",
    );
    dx_testing::write(
        &dir.path().join("test/dune"),
        "(test (libraries alcotest))\n",
    );
    let names: Vec<String> = ["lwt", "ppx_deriving", "alcotest", "bas"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Ocaml, dir.path(), &names).expect("usages");
    assert!(hits["lwt"].src);
    assert!(hits["ppx_deriving"].src);
    assert!(hits["alcotest"].test && !hits["alcotest"].src);
    assert!(!hits["bas"].src);
}

#[test]
fn paren_lock_skips_non_package_lines() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("x.lock");
    fs::write(
        &lock,
        "NUGET\n  remote: https://example.invalid\n    Foo.Bar (1.2.3 )\n      Dep.Only (>= 1.0)\n",
    )
    .expect("write");
    let pkgs = parse_paren_lock(&lock).expect("parse");
    assert_eq!(
        pkgs,
        BTreeMap::from([("foo.bar".to_owned(), "1.2.3".to_owned())])
    );
}

#[test]
fn parity_consistency_missing_lock_is_actionable() {
    let root = testdata_root();
    let man = root.join("rust/ok_used/Cargo.toml");
    let lock = root.join("rust/ok_used/MISSING.lock");
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Rust,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 2);
}

#[test]
fn parity_consistency_truth_table() {
    for eco in [
        Language::Rust,
        Language::Python,
        Language::Js,
        Language::Ts,
        Language::Go,
        Language::Java,
        Language::Kotlin,
        Language::Scala,
        Language::Csharp,
        Language::Fsharp,
        Language::Cc,
    ] {
        assert_eq!(consistency(eco, "ok_used"), 0, "{eco:?} ok_used");
        assert_eq!(consistency(eco, "stale"), 1, "{eco:?} stale");
        assert_eq!(consistency(eco, "unused"), 0, "{eco:?} unused");
        assert_eq!(
            consistency(eco, "transitive_shared"),
            0,
            "{eco:?} transitive"
        );
        assert_eq!(consistency(eco, "exception"), 0, "{eco:?} exception");
        assert_eq!(consistency(eco, "category"), 0, "{eco:?} category");
        assert_eq!(consistency(eco, "category_ok"), 0, "{eco:?} category_ok");
        assert_eq!(consistency(eco, "platform_optional"), 0, "{eco:?} platform");
    }
}

#[test]
fn parity_usage_truth_table() {
    for eco in [
        Language::Rust,
        Language::Python,
        Language::Js,
        Language::Ts,
        Language::Go,
        Language::Java,
        Language::Kotlin,
        Language::Scala,
        Language::Csharp,
        Language::Fsharp,
        Language::Cc,
    ] {
        let (ok_code, _) = usage(eco, "ok_used");
        assert_eq!(ok_code, 0, "{eco:?} ok_used usage");
        let (stale_code, _) = usage(eco, "stale");
        assert_eq!(stale_code, 0, "{eco:?} stale usage");
        let (unused_code, _) = usage(eco, "unused");
        assert_eq!(unused_code, 1, "{eco:?} unused usage");
        let (trans_code, _) = usage(eco, "transitive_shared");
        assert_eq!(trans_code, 0, "{eco:?} transitive usage");
        let (plat_code, _) = usage(eco, "platform_optional");
        assert_eq!(plat_code, 0, "{eco:?} platform usage");
        let (plat_unused_code, _) = usage(eco, "platform_optional_unused");
        assert_eq!(plat_unused_code, 1, "{eco:?} platform unused");
        let (cat_code, cat_err) = usage(eco, "category");
        assert_eq!(cat_code, 1, "{eco:?} category usage");
        assert!(
            cat_err.contains("category error"),
            "{eco:?} category error text: {cat_err}"
        );
        let (cat_ok_code, _) = usage(eco, "category_ok");
        assert_eq!(cat_ok_code, 0, "{eco:?} category_ok usage");
    }
}

#[test]
fn parser_error_paths_are_typed() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let jvm = dir.path().join("jvm_deps.toml");
    dx_testing::write(&jvm, "[[dep]]\nversion = \"1.0.0\"\n");
    let err = parse_jvm_manifest(&jvm).expect_err("missing group/artifact");
    assert!(
        err.to_string()
            .contains("jvm dep entry without group/artifact"),
        "{err}"
    );

    let cc = dir.path().join("cc_deps.toml");
    dx_testing::write(&cc, "[[dep]]\nversion = \"1.0.0\"\n");
    let cc_err = parse_cc_manifest(&cc).expect_err("missing name");
    assert!(
        cc_err.to_string().contains("cc dep entry without name"),
        "{cc_err}"
    );
}

#[test]
fn parsers_skip_unrecognized_lines() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let paket = dir.path().join("paket.dependencies");
    dx_testing::write(
        &paket,
        "# comment\nsource https://nuget.org/api/v2\nframework: net8.0\npin Something\nnuget Foo 1.0.0\n",
    );
    let deps = parse_dotnet_manifest(&paket).expect("parse");
    assert_eq!(deps.len(), 1);
    assert_eq!(deps["foo"].spec, "1.0.0");

    let gemfile = dir.path().join("Gemfile");
    dx_testing::write(
        &gemfile,
        "# frozen\nsource \"https://rubygems.org\"\nruby \"3.2.0\"\nputs \"skip\"\ngem \"rake\", \"1.0.0\"\n",
    );
    let gem_deps = parse_ruby_manifest(&gemfile).expect("parse");
    assert_eq!(gem_deps.len(), 1);
    assert_eq!(gem_deps["rake"].spec, "1.0.0");
}

#[test]
fn parsers_tolerate_missing_sections() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let rust_lock = dir.path().join("Cargo.lock");
    dx_testing::write(&rust_lock, "[metadata]\n");
    let pkgs = parse_rust_lock(&rust_lock).expect("parse");
    assert!(pkgs.is_empty());

    let pkg = dir.path().join("package.json");
    dx_testing::write(&pkg, "{\"devDependencies\": {\"dev\": \"1\"}}");
    let deps = parse_js_manifest(&pkg).expect("parse");
    assert_eq!(deps["dev"].category, "dev");

    let maven = dir.path().join("maven_install.json");
    dx_testing::write(&maven, "{\"compilation_level\": \"A\"}");
    let maven_pkgs = parse_jvm_lock(&maven).expect("parse");
    assert!(maven_pkgs.is_empty());

    let cc = dir.path().join("cc_lock.json");
    dx_testing::write(&cc, "{\"other\": {}}");
    let cc_pkgs = parse_cc_lock(&cc).expect("parse");
    assert!(cc_pkgs.is_empty());
    assert!(parse_cc_lock_sha(&cc).is_empty());

    let missing = dir.path().join("MISSING.json");
    assert!(parse_cc_lock_sha(&missing).is_empty());

    let bad = dir.path().join("bad.json");
    dx_testing::write(&bad, "{not json");
    assert!(parse_cc_lock_sha(&bad).is_empty());
}

#[test]
fn perl_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("perl/mixed");
    let manifest = base.join("cpanfile");
    let lock = base.join("cpanfile.snapshot");
    assert_eq!(consistency(Language::Perl, "mixed"), 0);
    let unused = find_unused(Language::Perl, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["Text::CSV"]);
    let missing = find_missing(Language::Perl, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("Try::Tiny", "lib/Hello.pm", 3)]);
}

#[test]
fn perl_lock_maps_provided_modules() {
    let root = testdata_root().join("perl/mixed/cpanfile.snapshot");
    let lock = parse_perl_lock(&root).expect("parse");
    assert_eq!(lock["Moo::Object"], "2.005005");
    assert_eq!(lock["Try::Tiny"], "0.32");
    assert!(!lock.contains_key("ExtUtils::MakeMaker"));
}

#[test]
fn perl_manifest_reads_phases_and_skips_perl() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let cpanfile = dir.path().join("cpanfile");
    dx_testing::write(
        &cpanfile,
        "requires 'perl', '5.020';\nrequires 'Moo', '== 2.005';\nrecommends 'JSON::XS';\ntest_requires 'Test::More', 0;\non 'test' => sub {\n    requires 'Test::Deep', '1.1';\n};\nbuild_requires \"Module::Build\";\n",
    );
    let deps = parse_perl_manifest(&cpanfile).expect("parse");
    assert!(!deps.contains_key("perl"));
    assert_eq!(deps["Moo"].spec, "== 2.005");
    assert_eq!(deps["Moo"].category, "prod");
    assert!(deps["JSON::XS"].optional);
    assert_eq!(deps["JSON::XS"].spec, "*");
    assert_eq!(deps["Test::More"].category, "dev");
    assert_eq!(deps["Test::Deep"].category, "dev");
    assert_eq!(deps["Test::Deep"].spec, ">= 1.1");
    assert_eq!(deps["Module::Build"].category, "build");
}

#[test]
fn perl_usage_covers_use_require_and_parent() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(&dir.path().join("a.pm"), "use Foo::Bar qw(x);\n");
    dx_testing::write(&dir.path().join("b.pl"), "require Baz;\n");
    dx_testing::write(&dir.path().join("c.pm"), "use parent -norequire, 'Qux';\n");
    dx_testing::write(&dir.path().join("t/d.t"), "use Test::More;\n");
    dx_testing::write(&dir.path().join("e.pm"), "use Foo::BarBaz;\n# use Nope;\n");
    let names: Vec<String> = ["Foo::Bar", "Baz", "Qux", "Test::More", "Nope"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Perl, dir.path(), &names).expect("usages");
    assert!(hits["Foo::Bar"].src);
    assert!(hits["Baz"].src);
    assert!(hits["Qux"].src);
    assert!(hits["Test::More"].test && !hits["Test::More"].src);
    assert!(!hits["Nope"].src);
    assert!(is_test_file(Language::Perl, Path::new("t/x.t")));
}

#[test]
fn php_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("php/mixed");
    let manifest = base.join("composer.json");
    let lock = base.join("composer.lock");
    assert_eq!(consistency(Language::Php, "mixed"), 0);
    let unused = find_unused(Language::Php, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["guzzlehttp/guzzle"]);
    let missing = find_missing(Language::Php, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("psr/log", "src/Hello.php", 5)]);
}

#[test]
fn php_lock_reads_both_package_lists() {
    let lock = testdata_root().join("php/mixed/composer.lock");
    let parsed = parse_php_lock(&lock).expect("parse");
    assert_eq!(parsed["monolog/monolog"], "3.5.0");
    assert_eq!(parsed["phpunit/phpunit"], "10.5.9");
}

#[test]
fn php_manifest_reads_require_and_skips_platform() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let manifest = dir.path().join("composer.json");
    dx_testing::write(
        &manifest,
        r#"{"require":{"php":">=8.1","ext-json":"*","Monolog/Monolog":"^3.0"},"require-dev":{"phpunit/phpunit":"^10"}}"#,
    );
    let deps = parse_php_manifest(&manifest).expect("parse");
    assert_eq!(deps.len(), 2);
    assert_eq!(deps["monolog/monolog"].spec, "^3.0");
    assert_eq!(deps["monolog/monolog"].category, "prod");
    assert_eq!(deps["phpunit/phpunit"].category, "dev");
}

#[test]
fn php_usage_covers_namespaces() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("a.php"),
        "<?php\nuse GuzzleHttp\\Client;\n",
    );
    dx_testing::write(
        &dir.path().join("b.php"),
        "<?php\nuse Symfony\\Component\\Console\\Application;\n",
    );
    dx_testing::write(
        &dir.path().join("c.php"),
        "<?php\n$x = new \\Monolog\\Logger('c');\n",
    );
    dx_testing::write(
        &dir.path().join("tests/dTest.php"),
        "<?php\nuse Mockery\\Mock;\n",
    );
    dx_testing::write(
        &dir.path().join("e.php"),
        "<?php\n// use Symfony\\Component\\Process\\Process;\n",
    );
    let names: Vec<String> = [
        "guzzlehttp/guzzle",
        "symfony/console",
        "monolog/monolog",
        "mockery/mockery",
        "symfony/process",
    ]
    .iter()
    .map(|name| (*name).to_owned())
    .collect();
    let hits = find_usages(Language::Php, dir.path(), &names).expect("usages");
    assert!(hits["guzzlehttp/guzzle"].src);
    assert!(hits["symfony/console"].src);
    assert!(hits["monolog/monolog"].src);
    assert!(hits["mockery/mockery"].test && !hits["mockery/mockery"].src);
    assert!(!hits["symfony/process"].src);
}

#[test]
fn pnpm_aliases_resolve_to_the_target_package() {
    let lock = "importers:\n  .:\n    dependencies:\n      mine:\n        specifier: npm:real@^1.0.0\n        version: real@1.4.0\npackages:\n  real@1.4.0: {}\n";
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
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(&dir.path().join("package.json"), manifest);
    dx_testing::write(&dir.path().join("pnpm-lock.yaml"), lock);
    js_consistency(dir.path())
}

#[test]
fn pnpm_handles_flow_multiline_scoped_and_peer_suffixes() {
    let lock = "importers:\n  .:\n    dependencies:\n      '@scope/Name': {specifier: ^1.0.0, version: 1.2.3(react@18.2.0)}\n      react:\n        specifier: ^18.0.0\n        version: 18.2.0\n    devDependencies:\n      dev:\n        specifier: \"1\"\n        version: >-\n          1.0.0\npackages:\n  '@scope/name@1.2.3(react@18.2.0)': {}\n  react@18.2.0: {}\n  dev@1.0.0: {}\n";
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
    let lock = "importers:\n  .:\n    dependencies:\n      lib:\n        specifier: workspace:*\n        version: link:../lib\n";
    assert_eq!(
        pnpm_check(r#"{"dependencies":{"lib":"workspace:*"}}"#, lock).0,
        0
    );
    let registry = "importers:\n  .:\n    dependencies:\n      lib:\n        specifier: workspace:*\n        version: 1.0.0\npackages:\n  lib@1.0.0: {}\n";
    assert_eq!(
        pnpm_check(r#"{"dependencies":{"lib":"workspace:*"}}"#, registry).0,
        1
    );
}

#[test]
fn pnpm_lock_lists_every_version() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("pnpm-lock.yaml");
    dx_testing::write(
        &lock,
        "packages:\n  foo@1.0.0: {}\n  foo@2.0.0: {}\n  '/@s/n@1.0.0(x@1)': {}\nsnapshots:\n  foo@2.0.0(y@1): {}\n",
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
        "importers: [1]\n",
        "importers:\n  .: 3\n",
        "importers:\n  .:\n    dependencies:\n      foo: 1.0.0\n",
        "importers:\n  .:\n    dependencies:\n      foo:\n        specifier: ^1.0.0\n",
        "importers:\n  .:\n    dependencies:\n      foo: {specifier: ^1.0.0, version: 1.0.0}\n    devDependencies:\n      foo: {specifier: ^1.0.0, version: 1.1.0}\n",
        "importers:\n  .: {}\n  ./: {}\n",
        "importers:\n  .:\n    dependencies:\n      foo: {specifier: ^1.0.0, version: 1.0.0}\npackages:\n  nokey: {}\n",
        "importers:\n  other: {}\n",
        "importers: {",
        "",
    ] {
        let (code, _, err) = pnpm_check(manifest, lock);
        assert_eq!(code, 1, "{lock}: {err}");
    }
    let (code, _, err) = pnpm_check(
        r#"{"dependencies":{"foo":"catalog:"}}"#,
        "importers:\n  .:\n    dependencies:\n      foo: {specifier: 'catalog:', version: 1.0.0}\npackages:\n  foo@1.0.0: {}\n",
    );
    assert_eq!(code, 1, "{err}");
}

#[test]
fn pnpm_missing_entry_and_missing_package_fail() {
    let lock = "importers:\n  .:\n    dependencies:\n      foo:\n        specifier: ^1.0.0\n        version: 1.0.0\npackages:\n  foo@2.0.0: {}\n";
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
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = "importers:\n  .:\n    dependencies:\n      foo: {specifier: ^2.0.0, version: 2.0.0}\n  packages/app:\n    dependencies:\n      foo: {specifier: ^1.0.0, version: 1.0.0}\npackages:\n  foo@1.0.0: {}\n  foo@2.0.0: {}\n";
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
    let lock = "dependencies:\n  foo:\n    specifier: ^1.0.0\n    version: 1.0.0\npackages:\n  foo@1.0.0: {}\n";
    assert_eq!(
        pnpm_check(r#"{"dependencies":{"foo":"^1.0.0"}}"#, lock).0,
        0
    );
}

#[test]
fn pnpm_specifier_drift_is_stale() {
    let lock = "importers:\n  .:\n    dependencies:\n      foo:\n        specifier: ^1.0.0\n        version: 1.5.0\npackages:\n  foo@1.5.0: {}\n";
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

#[test]
fn powershell_consistency_flags_old_install() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let psd1 = dir.path().join("M.psd1");
    let lock = dir.path().join("powershell.lock.json");
    dx_testing::write(
        &psd1,
        "@{ RequiredModules = @(@{ ModuleName = 'Pester'; ModuleVersion = '5.0.0' }) }\n",
    );
    dx_testing::write(
        &lock,
        r#"{"packages": [{"name": "Pester", "version": "4.10.1"}]}"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Powershell,
        &psd1,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("stale lock entry for 'Pester'"), "{err}");
}

#[test]
fn powershell_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("powershell/mixed");
    let manifest = base.join("Hello.psd1");
    let lock = base.join("powershell.lock.json");
    assert_eq!(consistency(Language::Powershell, "mixed"), 0);
    let unused = find_unused(Language::Powershell, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["PSReadLine"]);
    let missing =
        find_missing(Language::Powershell, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("known", "src/Hello.psm1", 2)]);
}

#[test]
fn powershell_manifest_reads_names_and_pins() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let psd1 = dir.path().join("M.psd1");
    dx_testing::write(
        &psd1,
        "@{\n  RequiredModules = @(\n    'A', # note\n    @{ ModuleName = 'B'; ModuleVersion = '1.2' },\n    @{ ModuleName = 'C'; RequiredVersion = '2.0'; GUID = 'x' },\n    @{ ModuleName = 'D'; ModuleVersion = '1.0'; MaximumVersion = '3.0' }\n  )\n  FunctionsToExport = @('Not-AModule')\n}\n",
    );
    let deps = parse_powershell_manifest(&psd1).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["a", "b", "c", "d"]);
    assert_eq!(deps["a"].raw, "A");
    assert_eq!(deps["a"].spec, "*");
    assert_eq!(deps["b"].spec, ">= 1.2");
    assert_eq!(deps["c"].spec, ">= 2.0, <= 2.0");
    assert_eq!(deps["d"].spec, ">= 1.0, <= 3.0");
}

#[test]
fn powershell_usage_covers_import_using_and_requires() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("a.ps1"),
        "Import-Module 'Foo.Bar' -Force\n",
    );
    dx_testing::write(&dir.path().join("b.psm1"), "using module Baz\n");
    dx_testing::write(&dir.path().join("c.ps1"), "#Requires -Modules Qux, Other\n");
    dx_testing::write(&dir.path().join("d.Tests.ps1"), "Import-Module Pester\n");
    dx_testing::write(
        &dir.path().join("e.ps1"),
        "Import-Module Foo.BarBaz\n# Import-Module Nope\n",
    );
    let names: Vec<String> = ["Foo.Bar", "Baz", "Other", "Pester", "Nope", "Foo"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Powershell, dir.path(), &names).expect("usages");
    assert!(hits["Foo.Bar"].src);
    assert!(hits["Baz"].src);
    assert!(hits["Other"].src);
    assert!(hits["Pester"].test && !hits["Pester"].src);
    assert!(!hits["Nope"].src);
    assert!(!hits["Foo"].src);
}

#[test]
fn python_lock_keeps_marker_forks() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("uv.lock");
    dx_testing::write(
        &lock,
        r#"
[[package]]
name = "numpy"
version = "1.26.4"
resolution-markers = ["python_full_version < '3.10'"]

[[package]]
name = "numpy"
version = "2.1.0"
resolution-markers = ["python_full_version >= '3.10'"]
"#,
    );
    let pkgs = parse_python_lock(&lock).expect("parse");
    assert_eq!(pkgs["numpy"], ["1.26.4", "2.1.0"]);
}

#[test]
fn python_lock_parses_and_falls_back() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("uv.lock");
    dx_testing::write(
        &lock,
        r#"
[[package]]
name = "pytest"
version = "8.0.0"
"#,
    );
    let pkgs = parse_python_lock(&lock).expect("parse");
    assert_eq!(pkgs["pytest"], ["8.0.0"]);
}

#[test]
fn python_lock_regex_fallback() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("uv.lock");
    dx_testing::write(&lock, "name = \"pytest\"\nversion = \"8.0.0\"\n");
    let pkgs = parse_python_lock(&lock).expect("parse");
    assert_eq!(pkgs["pytest"], ["8.0.0"]);
}

#[test]
fn python_manifest_covers_markers_and_groups() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("pyproject.toml");
    dx_testing::write(
        &man,
        r#"
[project]
name = "hello"
dependencies = ["pytest>=7", "win-only; sys_platform=='win32'", "plain"]

[project.optional-dependencies]
extra = ["opt-dep==1.0"]

[dependency-groups]
dev = ["helper==2.0"]
"#,
    );
    let deps = parse_python_manifest(&man).expect("parse");
    assert_eq!(deps["pytest"].category, "prod");
    assert!(deps["win_only"].platform);
    assert!(deps["opt_dep"].optional);
    assert_eq!(deps["helper"].category, "dev");
}

#[test]
fn python_manifest_malformed_entries() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let groups_only = dir.path().join("groups_only.toml");
    dx_testing::write(
        &groups_only,
        "[dependency-groups]\ndev = [\"left-pad==1.0\"]\n",
    );
    let groups_deps = parse_python_manifest(&groups_only).expect("parse");
    assert!(groups_deps.contains_key("left_pad"));

    let no_deps = dir.path().join("no_deps.toml");
    dx_testing::write(&no_deps, "[project]\nname = \"hello\"\n");
    let no_deps_map = parse_python_manifest(&no_deps).expect("parse");
    assert!(no_deps_map.is_empty());

    let odd = dir.path().join("odd.toml");
    dx_testing::write(
        &odd,
        r#"
[project]
dependencies = ["", "!!!", "extras[foo]", "[foo]"]

[project.optional-dependencies]
extra = "not-a-list"
bad = [""]

[dependency-groups]
grp = 5
grp2 = [""]
"#,
    );
    let odd_deps = parse_python_manifest(&odd).expect("parse");
    assert_eq!(odd_deps.len(), 1);
    assert_eq!(odd_deps["extras"].spec, "*");
}

#[test]
fn python_manifest_same_package_in_two_tables() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let cases = [
        (
            "[project]\ndependencies = [\"foo==1\"]\n\n[project.optional-dependencies]\nx = [\"foo==2\"]\n",
            "prod",
            "==1",
            false,
        ),
        (
            "[project]\ndependencies = [\"foo==1\"]\n\n[dependency-groups]\ndev = [\"foo==2\"]\n",
            "prod",
            "==1",
            false,
        ),
        (
            "[project]\ndependencies = [\"foo==1\"]\n\n[project.optional-dependencies]\nx = [\"foo==2\"]\n\n[dependency-groups]\ndev = [\"foo==3\"]\n",
            "prod",
            "==1",
            false,
        ),
        (
            "[dependency-groups]\ndev = [\"foo==3\"]\n\n[project]\ndependencies = [\"foo==1\"]\n",
            "prod",
            "==1",
            false,
        ),
        (
            "[project.optional-dependencies]\nx = [\"foo==2\"]\n\n[dependency-groups]\ndev = [\"foo==3\"]\n",
            "dev",
            "==2",
            true,
        ),
        (
            "[project]\ndependencies = [\"Foo-Bar==1\"]\n\n[dependency-groups]\ndev = [\"foo_bar==2\"]\n",
            "prod",
            "==1",
            false,
        ),
    ];
    for (body, category, spec, optional) in cases {
        let man = dir.path().join("pyproject.toml");
        dx_testing::write(&man, body);
        let deps = parse_python_manifest(&man).expect("parse");
        assert_eq!(deps.len(), 1, "{body}");
        let dep = deps.values().next().expect("one dep");
        assert_eq!(dep.category, category, "{body}");
        assert_eq!(dep.spec, spec, "{body}");
        assert_eq!(dep.optional, optional, "{body}");
    }
}

#[test]
fn python_requirement_specs_are_pep440() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("pyproject.toml");
    dx_testing::write(
        &man,
        r#"
[project]
name = "hello"
dependencies = ["bounded>=1,<2", "star", "compat~=1.4", "extras[bar,baz]==3.1"]
"#,
    );
    let deps = parse_python_manifest(&man).expect("parse");
    assert_eq!(deps["bounded"].spec, ">=1, <2");
    assert_eq!(deps["star"].spec, "*");
    assert_eq!(deps["compat"].spec, "~=1.4");
    assert_eq!(deps["extras"].spec, "==3.1");
    assert_eq!(deps["extras"].raw, "extras");
}

#[test]
fn python_satisfaction_is_pep440() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("pyproject.toml");
    dx_testing::write(
        &man,
        r#"
[project]
name = "hello"
dependencies = ["upper>=1.0,<2.0", "excluded!=1.2", "compatible~=1.4", "any"]
"#,
    );
    let lock = dir.path().join("uv.lock");
    dx_testing::write(
        &lock,
        r#"
[[package]]
name = "upper"
version = "2.5.0"

[[package]]
name = "excluded"
version = "1.3.0"

[[package]]
name = "compatible"
version = "1.5.0"

[[package]]
name = "any"
version = "0.1.0rc1"
"#,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Python,
        &man,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("stale lock entry for 'upper'"), "{err}");
    assert!(!err.contains("'excluded'"), "{err}");
    assert!(!err.contains("'compatible'"), "{err}");
    assert!(!err.contains("'any'"), "{err}");
}

#[test]
fn range_not_equal_clause_excludes_only_that_version() {
    assert!(satisfies_non_semver(">=1.0,!=1.5", "1.2"));
    assert!(!satisfies_non_semver(">=1.0,!=1.5", "1.5"));
    assert!(satisfies_non_semver("!=1.5,>=1.0", "1.2"));
}

#[test]
fn ruby_consistency_accepts_pessimistic() {
    for (locked, want) in [("3.13.0", 0), ("4.0.0", 1)] {
        let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
        dx_testing::write(
            &dir.path().join("Gemfile"),
            "source \"https://rubygems.org\"\n\ngem \"rspec\", \"~> 3.13\"\n",
        );
        dx_testing::write(
            &dir.path().join("Gemfile.lock"),
            &format!("GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec ({locked})\n"),
        );
        let mut out = String::new();
        let mut err = String::new();
        let code = exit_code(cmd_consistency(
            Language::Ruby,
            &dir.path().join("Gemfile"),
            &dir.path().join("Gemfile.lock"),
            &mut out,
            &mut err,
        ));
        assert_eq!(code, want, "{locked} {err}");
    }
}

#[test]
fn ruby_consistency_ok() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("Gemfile"),
        "source \"https://rubygems.org\"\n\ngem \"rspec\", \"3.13.0\"\n",
    );
    dx_testing::write(
        &dir.path().join("Gemfile.lock"),
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec (3.13.0)\n",
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Ruby,
        &dir.path().join("Gemfile"),
        &dir.path().join("Gemfile.lock"),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
}

#[test]
fn ruby_lock_parses_specs() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("Gemfile.lock"),
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    diff-lcs (1.5.0)\n    rspec (3.13.0)\n",
    );
    let pkgs = parse_paren_lock(&dir.path().join("Gemfile.lock")).expect("parse");
    assert_eq!(pkgs["rspec"], "3.13.0");
    assert_eq!(pkgs["diff-lcs"], "1.5.0");
}

#[test]
fn ruby_manifest_covers_gem_spec() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("Gemfile"),
        "source \"https://rubygems.org\"\n\ngem \"rspec\", \"3.13.0\"\ngem \"rake\"\n",
    );
    let deps = parse_ruby_manifest(&dir.path().join("Gemfile")).expect("parse");
    assert_eq!(deps["rspec"].spec, "3.13.0");
    assert_eq!(deps["rake"].spec, "*");
}

#[test]
fn rust_lock_keeps_every_version() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(
        &lock,
        r#"
[[package]]
name = "syn"
version = "1.0.109"

[[package]]
name = "syn"
version = "2.0.48"

[[package]]
name = "syn"
version = "2.0.48"
"#,
    );
    let pkgs = parse_rust_lock(&lock).expect("parse");
    assert_eq!(pkgs["syn"], ["1.0.109", "2.0.48"]);
}

#[test]
fn rust_lock_parses_packages() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("Cargo.lock");
    dx_testing::write(
        &lock,
        r#"
[[package]]
name = "anyhow"
version = "1.0.0"

[[package]]
name = "hello"
version = "0.0.0"
"#,
    );
    let pkgs = parse_rust_lock(&lock).expect("parse");
    assert_eq!(pkgs["anyhow"], ["1.0.0"]);
}

#[test]
fn rust_manifest_covers_all_categories() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(
        &man,
        r#"
[dependencies]
anyhow = "1"
opt-feat = { version = "1", optional = true }

[dev-dependencies]
helper = "2"

[build-dependencies]
codegen = "3"

[target.'cfg(target_os = "windows")'.dependencies]
win-only = "1"
"#,
    );
    let deps = parse_rust_manifest(&man).expect("parse");
    assert_eq!(deps["anyhow"].category, "prod");
    assert!(deps["opt-feat"].optional);
    assert_eq!(deps["helper"].category, "dev");
    assert_eq!(deps["codegen"].category, "build");
    assert!(deps["win-only"].platform);
}

#[test]
fn rust_manifest_keeps_alias_for_renamed_crate() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(
        &man,
        "[dependencies]\njson = { package = \"serde_json\", version = \"1\" }\n\n[target.'cfg(unix)'.dependencies]\npm2 = { package = \"Proc-Macro2\", version = \"1\" }\n",
    );
    let deps = parse_rust_manifest(&man).expect("parse");
    assert_eq!(deps["json"].raw, "json");
    assert_eq!(deps["json"].package, "serde_json");
    assert_eq!(deps["pm2"].raw, "pm2");
    assert_eq!(deps["pm2"].package, "proc-macro2");
}

#[test]
fn rust_manifest_odd_values_and_target_sections() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(
        &man,
        r#"
[dependencies]
int-ver = { version = 1 }
float-ver = { version = 1.5 }
bool-ver = { version = true }
arr-ver = { version = ["1"] }
odd = ["1"]

[target]
plain = "x"

[target.'cfg(unix)'.dev-dependencies]
dev-plat = "1"

[target.'cfg(unix)'.build-dependencies]
build-tab = { version = "2" }
weird = ["3"]
"#,
    );
    let deps = parse_rust_manifest(&man).expect("parse");
    assert_eq!(deps["int-ver"].spec, "1");
    assert_eq!(deps["float-ver"].spec, "1.5");
    assert_eq!(deps["bool-ver"].spec, "true");
    assert_eq!(deps["arr-ver"].spec, "*");
    assert_eq!(deps["odd"].spec, "*");
    assert_eq!(deps["dev-plat"].category, "dev");
    assert!(deps["dev-plat"].platform);
    assert_eq!(deps["build-tab"].category, "build");
    assert_eq!(deps["build-tab"].spec, "2");
    assert_eq!(deps["weird"].category, "build");
    assert_eq!(deps["weird"].spec, "*");
}

#[test]
fn rust_manifest_same_crate_in_two_tables() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let cases = [
        (
            "[dev-dependencies]\nfoo = \"2\"\n\n[dependencies]\nfoo = { version = \"1\", optional = true }\n",
            "prod",
            "1",
            false,
        ),
        (
            "[dependencies]\nfoo = { version = \"1\", optional = true }\n\n[dev-dependencies]\nfoo = \"2\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[build-dependencies]\nfoo = \"3\"\n\n[dependencies]\nfoo = \"1\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[dependencies]\nfoo = \"1\"\n\n[build-dependencies]\nfoo = \"3\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[build-dependencies]\nfoo = \"3\"\n\n[dev-dependencies]\nfoo = \"2\"\n",
            "build",
            "3",
            false,
        ),
        (
            "[dev-dependencies]\nfoo = \"2\"\n\n[build-dependencies]\nfoo = \"3\"\n",
            "build",
            "3",
            false,
        ),
        (
            "[target.'cfg(unix)'.dev-dependencies]\nfoo = \"2\"\n\n[dependencies]\nfoo = \"1\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[dependencies]\nfoo = \"1\"\n\n[target.'cfg(unix)'.dev-dependencies]\nfoo = \"2\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[target.'cfg(unix)'.dependencies]\nfoo = \"4\"\n\n[dependencies]\nfoo = \"1\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[dependencies]\nfoo = \"1\"\n\n[target.'cfg(unix)'.dependencies]\nfoo = \"4\"\n",
            "prod",
            "1",
            false,
        ),
        (
            "[target.'cfg(unix)'.dependencies]\nfoo = \"4\"\n\n[dev-dependencies]\nfoo = \"2\"\n",
            "prod",
            "4",
            true,
        ),
        (
            "[dev-dependencies]\nfoo = \"2\"\n\n[target.'cfg(unix)'.dependencies]\nfoo = \"4\"\n",
            "prod",
            "4",
            true,
        ),
    ];
    for (i, &(toml, cat, spec, platform)) in cases.iter().enumerate() {
        let man = dir.path().join(format!("Cargo{i}.toml"));
        dx_testing::write(&man, toml);
        let deps = parse_rust_manifest(&man).expect("parse");
        assert_eq!(deps.len(), 1, "{toml}");
        let foo = &deps["foo"];
        assert_eq!(foo.category, cat, "{toml}");
        assert_eq!(foo.spec, spec, "{toml}");
        assert_eq!(foo.platform, platform, "{toml}");
        assert_eq!(foo.optional, toml.contains("optional"), "{toml}");
    }
}

#[test]
fn semver_ecosystems_delegate_to_semver() {
    for eco in [Language::Rust, Language::Js, Language::Ts, Language::Go] {
        let name = eco.name();
        assert!(eco.uses_semver_grammar(), "{name}");
        assert!(satisfies_for(eco, "^1.2.3", "1.9.0"), "{name} caret");
        assert!(!satisfies_for(eco, "^1.2.3", "2.0.0"), "{name} caret major");
        assert!(satisfies_for(eco, "~1.2.3", "1.2.9"), "{name} tilde");
        assert!(!satisfies_for(eco, "~1.2.3", "1.3.0"), "{name} tilde minor");
        assert!(satisfies_for(eco, "1", "1.0.104"), "{name} bare major");
        assert!(!satisfies_for(eco, "1", "0.9.0"), "{name} bare major");
        assert!(satisfies_for(eco, ">=7", "8.0.0"), "{name} lower bound");
        assert!(!satisfies_for(eco, ">=7", "6.0.0"), "{name} lower bound");
        assert!(satisfies_for(eco, "v1.0.0", "v1.0.0"), "{name} go v prefix");
    }
}

#[test]
fn semver_ecosystems_keep_the_fallback_when_semver_cannot_parse() {
    for eco in [Language::Rust, Language::Js, Language::Ts, Language::Go] {
        assert!(satisfies_for(eco, "foo", "foo"), "{}", eco.name());
        assert!(!satisfies_for(eco, "foo", "bar"), "{}", eco.name());
        assert!(satisfies_for(eco, "", "1.0.0"), "{}", eco.name());
        assert!(satisfies_for(eco, "==1.0.0", "1.0.0"), "{}", eco.name());
        assert!(!satisfies_for(eco, "==1.0.0", "1.0.1"), "{}", eco.name());
    }
}

#[test]
fn swift_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("swift/mixed");
    let manifest = base.join("Package.swift");
    let lock = base.join("Package.resolved");
    assert_eq!(consistency(Language::Swift, "mixed"), 0);
    let unused = find_unused(Language::Swift, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["Vapor"]);
    let missing = find_missing(Language::Swift, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("Alamofire", "Sources/App/main.swift", 1)]);
}

#[test]
fn swift_lock_reads_every_resolved_format() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let v1 = dir.path().join("v1.resolved");
    dx_testing::write(
        &v1,
        r#"{"object":{"pins":[{"package":"Foo","repositoryURL":"https://github.com/a/Foo.git","state":{"branch":null,"revision":"abc","version":"1.0.0"}}]},"version":1}"#,
    );
    assert_eq!(parse_swift_lock(&v1).expect("v1")["foo"], "1.0.0");
    let lock_path = testdata_root().join("swift/mixed/Package.resolved");
    let lock = parse_swift_lock(&lock_path).expect("v2");
    assert_eq!(lock["swift-argument-parser"], "1.2.3");
}

#[test]
fn swift_manifest_bumps_short_and_prerelease_versions_and_rejects_bad_parts() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let manifest = dir.path().join("Package.swift");
    dx_testing::write(
        &manifest,
        "let package = Package(\n    dependencies: [\n        .package(url: \"https://github.com/a/short\", from: \"1.2\"),\n        .package(url: \"https://github.com/a/padded\", from: \"1.2.0\"),\n        .package(url: \"https://github.com/a/minor\", .upToNextMinor(from: \"1.2\")),\n        .package(url: \"https://github.com/a/pre\", .upToNextMinor(from: \"1.3.0-beta.1\")),\n    ]\n)\n",
    );
    let deps = parse_swift_manifest(&manifest).expect("parse");
    assert_eq!(deps["short"].spec, ">= 1.2, < 2.0.0");
    assert_eq!(deps["padded"].spec, ">= 1.2.0, < 2.0.0");
    assert_eq!(deps["minor"].spec, ">= 1.2, < 1.3.0");
    assert_eq!(deps["pre"].spec, ">= 1.3.0-beta.1, < 1.4.0");
    dx_testing::write(
        &manifest,
        "let package = Package(dependencies: [.package(url: \"https://github.com/a/bad\", from: \"1.x\")])\n",
    );
    let error = parse_swift_manifest(&manifest).expect_err("1.x is not a version");
    assert!(error.to_string().contains("wildcard"), "{error}");
}

#[test]
fn swift_manifest_reads_products_specs_and_skips_paths() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let manifest = dir.path().join("Package.swift");
    dx_testing::write(
        &manifest,
        "let package = Package(\n    dependencies: [\n        .package(url: \"https://github.com/a/Foo.git\", .upToNextMinor(from: \"1.2.0\")),\n        .package(path: \"../local\"),\n        .package(url: \"https://github.com/a/bar\", \"1.0.0\"..<\"2.0.0\"),\n        .package(url: \"https://github.com/a/baz\", branch: \"main\"),\n    ],\n    targets: [\n        .target(name: \"T\", dependencies: [.product(name: \"FooKit\", package: \"Foo\")]),\n        .testTarget(name: \"TTests\", dependencies: [.product(name: \"FooKit\", package: \"Foo\"), .product(name: \"Bar\", package: \"bar\")]),\n    ] // .package(url: \"https://github.com/a/commented\", from: \"1.0.0\")\n)\n",
    );
    let deps = parse_swift_manifest(&manifest).expect("parse");
    assert_eq!(deps["FooKit"].spec, ">= 1.2.0, < 1.3.0");
    assert_eq!(deps["FooKit"].category, "prod");
    assert_eq!(deps["FooKit"].package, "foo");
    assert_eq!(deps["Bar"].spec, ">= 1.0.0, < 2.0.0");
    assert_eq!(deps["Bar"].category, "dev");
    assert_eq!(deps["baz"].spec, "*");
    assert!(!deps.contains_key("commented") && !deps.contains_key("local"));
}

#[test]
fn swift_missing_reads_library_products_from_checkouts() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let lock = dir.path().join("Package.resolved");
    dx_testing::write(
        &dir.path().join(".build/checkouts/swift-log/Package.swift"),
        "products: [.library(name: \"Logging\", targets: [\"Logging\"])]",
    );
    let names = swift::module_candidates(&lock, "swift-log");
    assert_eq!(names, ["Logging"]);
    let nio_names = swift::module_candidates(&lock, "swift-nio");
    assert_eq!(nio_names, ["SwiftNio", "Nio"]);
}

#[test]
fn swift_usage_covers_import_forms() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(&dir.path().join("a.swift"), "import Foo\n");
    dx_testing::write(
        &dir.path().join("b.swift"),
        "@_exported import struct Bar.Thing\n",
    );
    dx_testing::write(&dir.path().join("Tests/c.swift"), "@testable import Baz\n");
    dx_testing::write(
        &dir.path().join("d.swift"),
        "import FooBar\n// import Nope\n",
    );
    let names: Vec<String> = ["Foo", "Bar", "Baz", "Nope"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Swift, dir.path(), &names).expect("usages");
    assert!(hits["Foo"].src && hits["Bar"].src);
    assert!(hits["Baz"].test && !hits["Baz"].src);
    assert!(!hits["Nope"].src);
}

#[test]
fn file_detection_per_eco() {
    assert!(is_test_file(Language::Rust, Path::new("a/tests/foo.rs")));
    assert!(is_test_file(Language::Python, Path::new("a/test_foo.py")));
    assert!(!is_test_file(Language::Python, Path::new("a/hello.py")));
    assert!(is_test_file(Language::Go, Path::new("a/foo_test.go")));
    assert!(is_test_file(Language::Js, Path::new("a/foo.test.js")));
    assert!(is_test_file(Language::Rust, Path::new("tests/foo.rs")));
    assert!(!is_test_file(Language::Rust, Path::new("src/latest.rs")));
    assert!(!is_test_file(Language::Rust, Path::new("src/contest.rs")));
    assert!(!is_test_file(Language::Rust, Path::new("src/testing.rs")));
}

#[test]
fn file_detection_ruby() {
    assert!(is_test_file(Language::Ruby, Path::new("a/foo_spec.rb")));
    assert!(is_test_file(Language::Ruby, Path::new("a/foo_test.rb")));
    assert!(!is_test_file(Language::Ruby, Path::new("a/foo.rb")));
}

fn testdata_root() -> PathBuf {
    for candidate in [
        env::var("TEST_SRCDIR")
            .ok()
            .zip(env::var("TEST_WORKSPACE").ok())
            .map(|(root, ws)| PathBuf::from(root).join(ws).join("cli/depcheck/testdata")),
        env::var("RUNFILES_DIR")
            .ok()
            .map(|root| PathBuf::from(root).join("_main/cli/depcheck/testdata")),
        env::var("CARGO_MANIFEST_DIR")
            .ok()
            .map(|root| PathBuf::from(root).join("testdata")),
        Some(PathBuf::from("cli/depcheck/testdata")),
    ]
    .into_iter()
    .flatten()
    {
        if candidate.is_dir() {
            return candidate;
        }
    }
    PathBuf::from("cli/depcheck/testdata")
}

#[test]
fn typed_errors_keep_display_and_source_chain() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let missing = dir.path().join("missing.toml");
    let err = parse_rust_manifest(&missing).expect_err("missing manifest");
    assert!(err.to_string().contains("unreadable manifest"), "{err}");
    assert!(Error::source(&err).is_some(), "chains io cause");
    let bad = dir.path().join("bad.toml");
    dx_testing::write(&bad, "not = [valid");
    let bad_err = parse_rust_manifest(&bad).expect_err("bad toml");
    assert!(
        bad_err.to_string().contains("unreadable manifest"),
        "{bad_err}"
    );
    assert!(Error::source(&bad_err).is_some(), "chains toml cause");
}

fn unused_and_missing(eco: Language) -> (Vec<String>, Vec<String>) {
    let base = testdata_root().join(eco_dir(eco)).join("mixed");
    let manifest = base.join(manifest_name(eco));
    let unused = find_unused(eco, &manifest, &base, &[]).expect("unused");
    let missing =
        find_missing(eco, &manifest, &base.join(lock_name(eco)), &base, &[]).expect("missing");
    (
        unused.into_iter().map(|dep| dep.name).collect(),
        missing.into_iter().map(|dep| dep.name).collect(),
    )
}

fn usage(eco: Language, case: &str) -> (i32, String) {
    let root = testdata_root();
    let base = root.join(eco_dir(eco)).join(case);
    let man = base.join(manifest_name(eco));
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_usage(eco, &man, &base, &mut out, &mut err));
    (code, err)
}

#[test]
fn usage_cmd_error_paths() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(&man, "[dependencies]\nanyhow = \"1\"\n");
    let src = dir.path().join("src");
    dx_testing::write(&src.join("lib.rs"), "use anyhow::Result;\n");
    let mut out = String::new();
    let mut err = String::new();

    let code = exit_code(cmd_usage(
        Language::Rust,
        &dir.path().join("MISSING.toml"),
        &src,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 2);
    assert!(err.contains("manifest missing"), "{err}");

    err.clear();
    let missing_dir_code = exit_code(cmd_usage(
        Language::Rust,
        &man,
        &dir.path().join("MISSING_DIR"),
        &mut out,
        &mut err,
    ));
    assert_eq!(missing_dir_code, 2);
    assert!(err.contains("sources missing"), "{err}");

    err.clear();
    let bad = dir.path().join("bad.toml");
    dx_testing::write(&bad, "not = [valid");
    let error = cmd_usage(Language::Rust, &bad, &src, &mut out, &mut err).expect_err("bad");
    assert_eq!(error.kind(), ErrorKind::Failure);
    assert!(err.contains("unreadable manifest"), "{err}");
}

#[test]
fn usage_matches_renamed_crate_by_alias() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(&man, RENAMED_MANIFEST);
    dx_testing::write(&dir.path().join("src/lib.rs"), "use json::Value;\n");
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_usage(
        Language::Rust,
        &man,
        dir.path(),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
}

fn usage_of(eco: Language, files: &[(&str, &str)], dep: &str) -> Usage {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    for &(rel, text) in files {
        dx_testing::write(&dir.path().join(rel), text);
    }
    find_usages(eco, dir.path(), &[dep.to_owned()]).expect("usages")[dep]
}

#[test]
fn usage_patterns_cc_include() {
    assert!(!hits(
        Language::Cc,
        "a.cc",
        "#include \"zlib_wrapper.h\"\n",
        "zlib"
    ));
    assert!(hits(Language::Cc, "a.cc", "#include <zlib.h>\n", "zlib"));
    assert!(hits(
        Language::Cc,
        "a.cc",
        "#include <zlib/zlib.h>\n",
        "zlib"
    ));
    assert!(hits(
        Language::Cc,
        "a.cc",
        "#include \"greet/greet.h\"\n",
        "greet"
    ));
}

#[test]
fn usage_patterns_js_subpath_and_side_effect() {
    assert!(hits(
        Language::Js,
        "a.js",
        "import debounce from 'lodash/debounce';\n",
        "lodash"
    ));
    assert!(hits(
        Language::Ts,
        "a.ts",
        "const x = require(\"@scope/pkg/sub\");\n",
        "@scope/pkg"
    ));
    assert!(hits(Language::Js, "a.js", "import 'pkg';\n", "pkg"));
    assert!(hits(
        Language::Js,
        "a.js",
        "const m = await import('pkg/x');\n",
        "pkg"
    ));
    assert!(!hits(
        Language::Js,
        "a.js",
        "import x from 'lodash-es';\n",
        "lodash"
    ));
    assert!(!hits(
        Language::Js,
        "a.js",
        "import d from 'lodash.debounce';\n",
        "lodash"
    ));
}

#[test]
fn usage_patterns_jvm_group_and_artifact() {
    assert!(!hits(
        Language::Java,
        "A.java",
        "import org.foo.other.X;\n",
        "org.foo:core"
    ));
    assert!(!hits(
        Language::Java,
        "A.java",
        "import a.core.B;\n",
        "org.foo:core"
    ));
    assert!(hits(
        Language::Java,
        "A.java",
        "import org.foo.core.X;\n",
        "org.foo:core"
    ));
    assert!(hits(
        Language::Java,
        "A.java",
        "import org.junit.Test;\n",
        "junit:junit"
    ));
    assert!(hits(
        Language::Java,
        "A.java",
        "import static org.foo.core.X.y;\n",
        "org.foo:core"
    ));
    assert!(hits(
        Language::Scala,
        "A.scala",
        "import zio._\n",
        "dev.zio:zio"
    ));
    assert!(hits(
        Language::Scala,
        "A.scala",
        "import zio.{ZIO, Console}\n",
        "dev.zio:zio"
    ));
    assert!(hits(
        Language::Scala,
        "A.scala",
        "import upickle.default._\n",
        "com.lihaoyi:upickle"
    ));
    assert!(!hits(
        Language::Scala,
        "A.scala",
        "import other.zio.X\n",
        "dev.zio:zio"
    ));
    assert!(hits(
        Language::Kotlin,
        "A.kt",
        "import example.greet.Greeter\n",
        "example:greet"
    ));
}

#[test]
fn usage_patterns_root_under_tests_dir_stays_src() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let root = dir.path().join("tests/fixtures/x");
    dx_testing::write(&root.join("src/lib.rs"), "use anyhow::Result;\n");
    let usage =
        find_usages(Language::Rust, &root, &["anyhow".to_owned()]).expect("usages")["anyhow"];
    assert!(usage.src && !usage.test);
}

#[test]
fn usage_patterns_rust_local_module_shadows_crate() {
    assert!(!hits(
        Language::Rust,
        "src/lib.rs",
        "mod config;\nfn f() { config::load(); }\n",
        "config"
    ));
    assert!(!hits(
        Language::Rust,
        "src/lib.rs",
        "pub(crate) mod config {\n}\nuse config::X;\n",
        "config"
    ));
    assert!(!hits(
        Language::Rust,
        "src/lib.rs",
        "fn f() { crate::config::x(); self::config::y(); }\n",
        "config"
    ));
    assert!(hits(
        Language::Rust,
        "src/lib.rs",
        "mod config;\nextern crate config;\n",
        "config"
    ));
    assert!(hits(
        Language::Rust,
        "src/lib.rs",
        "mod config;\nfn f() { ::config::x(); }\n",
        "config"
    ));
    assert!(hits(
        Language::Rust,
        "src/lib.rs",
        "use config::X;\n",
        "config"
    ));
    assert!(hits(
        Language::Rust,
        "src/lib.rs",
        "fn f() {\nanyhow::bail!(\"x\");\n}\n",
        "anyhow"
    ));
}

#[test]
fn usage_patterns_rust_test_file_detection() {
    for rel in ["src/latest.rs", "src/contest.rs"] {
        let usage = usage_of(Language::Rust, &[(rel, "use anyhow::Result;\n")], "anyhow");
        assert!(usage.src && !usage.test, "{rel}");
    }
    for rel in [
        "src/tests.rs",
        "src/x_test.rs",
        "tests/a.rs",
        "benches/b.rs",
    ] {
        let usage = usage_of(Language::Rust, &[(rel, "use anyhow::Result;\n")], "anyhow");
        assert!(usage.test && !usage.src, "{rel}");
    }
    let usage = usage_of(
        Language::Rust,
        &[("src/helpers.rs", "#![cfg(test)]\nuse anyhow::Result;\n")],
        "anyhow",
    );
    assert!(usage.test && !usage.src);
}

#[test]
fn usage_python_prod_and_dev_dep_used_only_by_tests() {
    for (src, want) in [("x = 1\n", 1), ("import foo\n", 0)] {
        let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
        dx_testing::write(
            &dir.path().join("pyproject.toml"),
            "[project]\nname = \"hello\"\ndependencies = [\"foo\"]\n\n[dependency-groups]\ndev = [\"foo\"]\n",
        );
        dx_testing::write(&dir.path().join("src/mod.py"), src);
        dx_testing::write(&dir.path().join("tests/test_it.py"), "import foo\n");
        let mut out = String::new();
        let mut err = String::new();
        let code = exit_code(cmd_usage(
            Language::Python,
            &dir.path().join("pyproject.toml"),
            dir.path(),
            &mut out,
            &mut err,
        ));
        assert_eq!(code, want, "{err}");
        assert_eq!(err.contains("used only by tests"), want == 1, "{err}");
    }
}

#[test]
fn usage_rust_build_only_is_category_error() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("Cargo.toml"),
        "[dependencies]\ncodegen = \"3\"\n",
    );
    dx_testing::write(
        &dir.path().join("build.rs"),
        "fn main() { codegen::generate(); }\n",
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_usage(
        Language::Rust,
        &dir.path().join("Cargo.toml"),
        dir.path(),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("used only by build tooling"), "{err}");
}

#[test]
fn usage_rust_prod_and_dev_dep_used_only_by_tests() {
    for (lib, want) in [("pub fn f() {}\n", 1), ("pub fn f() { foo::y(); }\n", 0)] {
        let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
        dx_testing::write(
            &dir.path().join("Cargo.toml"),
            "[dependencies]\nfoo = \"1\"\n\n[dev-dependencies]\nfoo = \"1\"\n",
        );
        dx_testing::write(&dir.path().join("src/lib.rs"), lib);
        dx_testing::write(&dir.path().join("tests/it.rs"), "fn t() { foo::x(); }\n");
        let mut out = String::new();
        let mut err = String::new();
        let code = exit_code(cmd_usage(
            Language::Rust,
            &dir.path().join("Cargo.toml"),
            dir.path(),
            &mut out,
            &mut err,
        ));
        assert_eq!(code, want, "{err}");
        assert_eq!(err.contains("used only by tests"), want == 1, "{err}");
    }
}

#[test]
fn versions_equal_pads_trailing_zeros() {
    assert!(versions_equal("4.0.0", "4.0"));
    assert!(versions_equal("2.0", "2.0.0"));
    assert!(versions_equal("1.0.0", "1.0.0"));
    assert!(!versions_equal("4.0.0", "4.1"));
    assert!(!versions_equal("1.0.0-alpha", "1.0.0"));
    assert!(versions_equal("1.0.0+build", "1.0.0+build"));
    assert!(!versions_equal("1.0.0+cpu", "1.0.0+cu118"));
    assert!(versions_equal("7.0.8.1", "7.0.8.1.0"));
}

fn workspace_paths(dir: &Path) -> [PathBuf; 14] {
    [
        dir.join("Cargo.toml"),
        dir.join("Cargo.lock"),
        dir.join("pyproject.toml"),
        dir.join("uv.lock"),
        dir.join("package.json"),
        dir.join("pnpm-lock.yaml"),
        dir.join("go.mod"),
        dir.join("go.sum"),
        dir.join("MODULE.bazel"),
        dir.join("maven_install.json"),
        dir.join("paket.dependencies"),
        dir.join("paket.lock"),
        dir.join("Gemfile"),
        dir.join("Gemfile.lock"),
    ]
}

fn write_workspace_locks(dir: &Path, stale_cargo: bool) {
    dx_testing::write(&dir.join("Cargo.toml"), "[dependencies]\nanyhow = \"1\"\n");
    dx_testing::write(
        &dir.join("Cargo.lock"),
        if stale_cargo {
            "[[package]]\nname = \"anyhow\"\nversion = \"0.9.0\"\n"
        } else {
            "[[package]]\nname = \"anyhow\"\nversion = \"1.0.0\"\n"
        },
    );
    dx_testing::write(
        &dir.join("pyproject.toml"),
        "[project]\nname = \"x\"\nversion = \"0.1.0\"\ndependencies = [\"anyhow>=1\"]\n",
    );
    dx_testing::write(
        &dir.join("uv.lock"),
        "[[package]]\nname = \"anyhow\"\nversion = \"1.0.0\"\n",
    );
    dx_testing::write(
        &dir.join("package.json"),
        "{\"dependencies\": {\"left-pad\": \"^1.0.0\"}}",
    );
    dx_testing::write(
        &dir.join("pnpm-lock.yaml"),
        "importers:\n  .:\n    dependencies:\n      left-pad:\n        specifier: ^1.0.0\n        version: 1.0.0\npackages:\n  left-pad@1.0.0:\n    resolution: {integrity: sha512-x}\n",
    );
    dx_testing::write(
        &dir.join("go.mod"),
        "module example.com/x\n\ngo 1.24\n\nrequire github.com/google/go-cmp v0.5.0\n",
    );
    dx_testing::write(
        &dir.join("go.sum"),
        "github.com/google/go-cmp v0.5.0 h1:abc=\ngithub.com/google/go-cmp v0.5.0/go.mod h1:def=\n",
    );
    dx_testing::write(&dir.join("MODULE.bazel"), MODULE_JUNIT);
    dx_testing::write(
        &dir.join("maven_install.json"),
        "{\"artifacts\": {\"junit:junit\": {\"version\": \"4.13.2\"}}}",
    );
    dx_testing::write(
        &dir.join("paket.dependencies"),
        "source https://nuget.org/api/v2\nnuget FSharp.Core 10.1.201\n",
    );
    dx_testing::write(
        &dir.join("paket.lock"),
        "NUGET\n  remote: https://nuget.org/api/v2\n    FSharp.Core (10.1.201)\n",
    );
    dx_testing::write(
        &dir.join("Gemfile"),
        "source \"https://rubygems.org\"\n\ngem \"rspec\", \"~> 3.13\"\n",
    );
    dx_testing::write(
        &dir.join("Gemfile.lock"),
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec (3.13.0)\n",
    );
}

#[test]
fn zig_consistency_flags_stale_hash() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let zon = dir.path().join("build.zig.zon");
    let lock = dir.path().join("zig.lock.json");
    dx_testing::write(
        &zon,
        ".{ .dependencies = .{ .a = .{ .url = \"u\", .hash = \"new\" } } }\n",
    );
    dx_testing::write(&lock, r#"{"packages": [{"name": "a", "version": "old"}]}"#);
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Zig,
        &zon,
        &lock,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 1);
    assert!(err.contains("stale hash for 'a'"), "{err}");
}

#[test]
fn zig_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("zig/mixed");
    let manifest = base.join("build.zig.zon");
    let lock = base.join("zig.lock.json");
    assert_eq!(consistency(Language::Zig, "mixed"), 0);
    let unused = find_unused(Language::Zig, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["clap"]);
    let missing = find_missing(Language::Zig, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("known", "src/main.zig", 2)]);
}

#[test]
fn zig_manifest_reads_hashes_lazy_and_skips_paths() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    let zon = dir.path().join("build.zig.zon");
    dx_testing::write(
        &zon,
        ".{\n    .dependencies = .{\n        .a = .{ .url = \"u\", .hash = \"h1\" },\n        .@\"b-c\" = .{ .url = \"u\", .hash = \"h2\", .lazy = true },\n        .p = .{ .path = \"p\" },\n        // .d = .{ .hash = \"h3\" },\n    },\n}\n",
    );
    let deps = parse_zig_manifest(&zon).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["a", "b-c"]);
    assert_eq!(deps["a"].sha256, "h1");
    assert!(!deps["a"].optional);
    assert!(deps["b-c"].optional);
}

#[test]
fn zig_usage_covers_dependency_calls_and_imports() {
    let dir = dx_test_scratch::scratch("dx-depcheck-").expect("scratch");
    dx_testing::write(
        &dir.path().join("build.zig"),
        "const d = b.lazyDependency(\"lz\", .{});\n",
    );
    dx_testing::write(&dir.path().join("a.zig"), "const x = @import(\"imp\");\n");
    dx_testing::write(
        &dir.path().join("b_test.zig"),
        "const y = @import(\"tst\");\n",
    );
    dx_testing::write(&dir.path().join("c.zig"), "const z = @import(\"impx\");\n");
    let names: Vec<String> = ["lz", "imp", "tst", "other"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Zig, dir.path(), &names).expect("usages");
    assert!(hits["lz"].src);
    assert!(hits["imp"].src);
    assert!(hits["tst"].test && !hits["tst"].src);
    assert!(!hits["other"].src);
}
