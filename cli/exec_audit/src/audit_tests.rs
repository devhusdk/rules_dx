use super::{
    AuditError, QueryBazel, no_dependency_sets, parse_locked_for_configured, uncovered_message,
};
use crate::audit_locks::{LockPaths, bazel_inputs_for_configured};
use core::cell::RefCell;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet};
use dx_audit::vuln::LockedPackage;
use dx_error::{DxError, Location};
use dx_plan::plan;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_test_scratch::{TempDir, tempdir, write_file};
use dx_tool_resolve::Bazel as _;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::Path;

struct Recorder(RefCell<Vec<Vec<String>>>);

impl QueryRunner for Recorder {
    #[inline]
    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.0.borrow_mut().push(argv.to_vec());
        Ok(QueryResult {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

fn unreadable_lock_error(ecosystem: Ecosystem, lock: &str) -> Option<AuditError> {
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem,
        locks: vec![lock.to_owned()],
        manifests: Vec::new(),
        name: "deps".to_owned(),
        repository: None,
        unread: None,
    };
    let locks = vec![(lock.to_owned(), "{}".to_owned())];
    parse_locked_for_configured(Path::new("/ws"), &set, &locks).err()
}

#[test]
fn uncovered_message_names_the_set_and_its_backend() {
    let cases = [
        (
            "tools",
            "uv",
            "failed to assess tools: no advisory backend for set tools (uv); accept it with an [[uncovered]] entry in security.toml",
        ),
        (
            "powershell",
            "powershell",
            "failed to assess powershell: no advisory backend for PowerShell Gallery modules; NuGet.org advisories do not apply; accept it with an [[uncovered]] entry in security.toml",
        ),
        (
            "rocks",
            "luarocks",
            "failed to assess rocks: no advisory backend for LuaRocks rocks; OSV defines no LuaRocks ecosystem (https://ossf.github.io/osv-schema/); accept it with an [[uncovered]] entry in security.toml",
        ),
    ];
    for (label, ecosystem, expected) in cases {
        assert_eq!(uncovered_message(label, ecosystem), expected, "{ecosystem}");
    }
}

#[test]
fn set_without_a_readable_lock_fails() {
    let cases = [
        (
            Ecosystem::Cargo,
            "deps.lock",
            dependency_sets::cargo_lock().expect("cargo lock name"),
        ),
        (
            Ecosystem::Nuget,
            "other.lock",
            dependency_sets::paket_lock().expect("paket lock name"),
        ),
        (Ecosystem::Maven, "pins.txt", "a maven .json lock"),
    ];
    for (ecosystem, lock, want) in cases {
        match unreadable_lock_error(ecosystem, lock) {
            Some(AuditError::LockUnsupported { set, expected }) => {
                assert_eq!((set.as_str(), expected), ("deps", want), "{lock}");
            }
            other => panic!("{lock}: {other:?}"),
        }
    }
}

fn locked_in(
    workspace: &Path,
    ecosystem: Ecosystem,
    lock: &str,
    text: &str,
    manifests: &[&str],
) -> Result<(Vec<LockedPackage>, LockPaths), AuditError> {
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem,
        locks: vec![lock.to_owned()],
        manifests: manifests.iter().map(|rel| (*rel).to_owned()).collect(),
        name: "deps".to_owned(),
        repository: None,
        unread: None,
    };
    let locks = vec![(lock.to_owned(), text.to_owned())];
    parse_locked_for_configured(workspace, &set, &locks)
}

fn found_in(
    workspace: &Path,
    ecosystem: Ecosystem,
    lock: &str,
    text: &str,
    manifests: &[&str],
) -> Vec<(String, String)> {
    let (packages, _) = locked_in(workspace, ecosystem, lock, text, manifests).expect("parses");
    packages
        .into_iter()
        .map(|package| (package.name, package.source.address()))
        .collect()
}

fn locked_names(ecosystem: Ecosystem, lock: &str, text: &str) -> Vec<(String, String)> {
    let (packages, _) = locked_in(Path::new("/ws"), ecosystem, lock, text, &[]).expect("parses");
    packages
        .into_iter()
        .map(|package| (package.name, package.version))
        .collect()
}

fn go_mod_with(directory: &str) -> String {
    format!(
        "module example.com/app\n\ngo 1.22\n\nrequire example.com/dep v1.0.0\n\nreplace example.com/dep => {directory}\n"
    )
}

fn workspace_beside_far() -> TempDir {
    let scratch = tempdir("audit-directory-");
    for rel in [
        "ws/app/near/keep",
        "ws/libs/near/keep",
        "far/keep",
        "ws/MODULE.bazel",
        "wsx/far/keep",
    ] {
        write_file(scratch.path(), rel, "");
    }
    scratch
}

#[test]
fn a_directory_package_is_kept_only_when_it_lies_outside_the_workspace() {
    let scratch = workspace_beside_far();
    let root = dx_path::posix(scratch.path());
    let workspace = scratch.path().join("ws");
    for (directory, kept) in [
        (".".to_owned(), false),
        ("..".to_owned(), false),
        ("../libs/near".to_owned(), false),
        ("../../far".to_owned(), true),
        ("near/../../../far".to_owned(), true),
        (format!("{root}/ws/libs/near"), false),
        (format!("{root}/ws"), false),
        (format!("{root}/ws/../far"), true),
        (format!("{root}/wsx/far"), true),
        (format!("{root}/far"), true),
    ] {
        let text = go_mod_with(&directory);
        let names = found_in(&workspace, Ecosystem::Go, "app/go.mod", &text, &[]);
        assert_eq!(names.len(), usize::from(kept), "{directory}: {names:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_that_leaves_the_workspace_does_not_hide_its_package() {
    let scratch = workspace_beside_far();
    let workspace = scratch.path().join("ws");
    symlink("../../far", workspace.join("libs/linked")).expect("links");
    assert_eq!(
        found_in(
            &workspace,
            Ecosystem::Go,
            "app/go.mod",
            &go_mod_with("../libs/linked"),
            &[]
        ),
        [("example.com/dep".to_owned(), "../libs/linked".to_owned())]
    );
    let member = "version = 1\nrequires-python = \">=3.12\"\n\n[manifest]\nmembers = [\"linked\"]\n\n[[package]]\nname = \"linked\"\nversion = \"1.0\"\nsource = { editable = \"libs/linked\" }\n";
    assert_eq!(
        found_in(&workspace, Ecosystem::Uv, "uv.lock", member, &[]),
        [("linked".to_owned(), "libs/linked".to_owned())]
    );
}

#[test]
fn a_directory_that_does_not_resolve_is_an_error() {
    let scratch = workspace_beside_far();
    let error = locked_in(
        &scratch.path().join("ws"),
        Ecosystem::Go,
        "app/go.mod",
        &go_mod_with("../libs/gone"),
        &[],
    )
    .expect_err("a missing folder");
    let message = error.to_string();
    assert!(
        message.starts_with(
            "could not resolve ../libs/gone, the folder of example.com/dep in app/go.mod: "
        ),
        "{message}"
    );
}

#[test]
fn cargo_and_pnpm_packages_outside_the_workspace_are_kept() {
    let scratch = workspace_beside_far();
    let root = scratch.path();
    let workspace = root.join("ws");
    write_file(
        root,
        "ws/rs/Cargo.toml",
        "[package]\nname = \"app\"\n[dependencies]\nnear = { path = \"near\" }\nfar = { path = \"../../far\" }\n",
    );
    write_file(
        root,
        "ws/rs/near/Cargo.toml",
        "[package]\nname = \"near\"\n",
    );
    write_file(root, "far/Cargo.toml", "[package]\nname = \"far\"\n");
    let locked = |names: &[&str]| {
        let entries: Vec<String> = names
            .iter()
            .map(|name| format!("[[package]]\nname = \"{name}\"\nversion = \"0.1.0\"\n"))
            .collect();
        entries.join("\n")
    };
    let manifests = ["rs/Cargo.toml"];
    assert_eq!(
        found_in(
            &workspace,
            Ecosystem::Cargo,
            "rs/Cargo.lock",
            &locked(&["app", "far", "near"]),
            &manifests,
        ),
        [("far".to_owned(), "../../far".to_owned())]
    );
    let unknown = locked_in(
        &workspace,
        Ecosystem::Cargo,
        "rs/Cargo.lock",
        &locked(&["app", "lost"]),
        &manifests,
    )
    .expect_err("an undeclared crate")
    .to_string();
    assert!(
        unknown.contains("no Cargo.toml of deps declares the path crate lost"),
        "{unknown}"
    );
    let pnpm = "lockfileVersion: '9.0'\nimporters:\n  app:\n    dependencies:\n      far:\n        specifier: link:../../far\n        version: link:../../far\n      near:\n        specifier: link:../libs/near\n        version: link:../libs/near\n";
    assert_eq!(
        found_in(&workspace, Ecosystem::Npm, "pnpm-lock.yaml", pnpm, &[]),
        [("far".to_owned(), "../far".to_owned())]
    );
}

#[test]
fn fpm_lock_packages_are_audited() {
    let text = r#"{"schema": 1, "packages": [{"name": "alpha", "version": "v0.1.0"}]}"#;
    assert_eq!(
        locked_names(Ecosystem::Fpm, "native/fpm.lock.json", text),
        [("alpha".to_owned(), "v0.1.0".to_owned())]
    );
}

#[test]
fn hex_lock_packages_are_audited() {
    let text = r#"{"ecosystem": "hex", "packages": [{"name": "plug", "version": "1.15.0"}]}"#;
    assert_eq!(
        locked_names(Ecosystem::Hex, "third_party/elixir/hex.lock.json", text),
        [("plug".to_owned(), "1.15.0".to_owned())]
    );
}

#[test]
fn opam_set_audits_the_opam_locked_files_only() {
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem: Ecosystem::Opam,
        locks: vec![
            "app/app.opam.locked".to_owned(),
            "app/opam.lock.json".to_owned(),
        ],
        manifests: Vec::new(),
        name: "app_opam".to_owned(),
        repository: None,
        unread: None,
    };
    let locks = vec![
        (
            "app/app.opam.locked".to_owned(),
            "opam-version: \"2.0\"\nname: \"app\"\ndepends: [\n  \"astring\" {= \"0.8.5\"}\n]\n"
                .to_owned(),
        ),
        (
            "app/opam.lock.json".to_owned(),
            r#"{"ecosystem": "opam", "packages": []}"#.to_owned(),
        ),
    ];
    let (packages, _) =
        parse_locked_for_configured(Path::new("/ws"), &set, &locks).expect("parses");
    let names: Vec<_> = packages
        .into_iter()
        .map(|package| (package.name, package.version))
        .collect();
    assert_eq!(names, [("astring".to_owned(), "0.8.5".to_owned())]);
}

#[test]
fn a_platform_gem_is_named_with_the_lock_that_holds_it() {
    let paths = ["app/gems.lock", "app/Gemfile.lock"].map(str::to_owned);
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem: Ecosystem::Ruby,
        locks: paths.to_vec(),
        manifests: Vec::new(),
        name: "app_gems".to_owned(),
        repository: None,
        unread: None,
    };
    let gems = "GEM\n  specs:\n    a (1.0)\n    a (1.0-java)\n    b (2.0-x86_64-linux)\n";
    let locks: Vec<(String, String)> = paths
        .into_iter()
        .zip(["", gems])
        .map(|(path, text)| (path, text.to_owned()))
        .collect();
    let (packages, lock_paths) =
        parse_locked_for_configured(Path::new("/ws"), &set, &locks).expect("parses");
    assert_eq!(packages.len(), 3);
    for package in &packages {
        for version in [&package.version, &package.displayed_version()] {
            assert_eq!(lock_paths.of(&package.name, version), "app/Gemfile.lock");
        }
    }
}

#[test]
fn a_malformed_gemfile_lock_is_named_with_its_line() {
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem: Ecosystem::Ruby,
        locks: vec!["app/Gemfile.lock".to_owned()],
        manifests: Vec::new(),
        name: "app_gems".to_owned(),
        repository: None,
        unread: None,
    };
    let locks = vec![(
        "app/Gemfile.lock".to_owned(),
        "GEM\n  specs:\n   a (1.0)\n".to_owned(),
    )];
    let message = parse_locked_for_configured(Path::new("/ws"), &set, &locks)
        .err()
        .map(|error| error.to_string());
    assert_eq!(
        message.as_deref(),
        Some(
            "could not parse app/Gemfile.lock: invalid Gemfile.lock: cannot read the line \"a (1.0)\" on line 3"
        )
    );
}

#[test]
fn a_malformed_paket_lock_is_named_with_its_line() {
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem: Ecosystem::Nuget,
        locks: vec!["app/paket.lock".to_owned()],
        manifests: Vec::new(),
        name: "app_nuget".to_owned(),
        repository: None,
        unread: None,
    };
    let locks = vec![(
        "app/paket.lock".to_owned(),
        "NUGET\n  remote: x\n   A (1.0)\n".to_owned(),
    )];
    let message = parse_locked_for_configured(Path::new("/ws"), &set, &locks)
        .err()
        .map(|error| error.to_string());
    assert_eq!(
        message.as_deref(),
        Some(
            "could not parse app/paket.lock: invalid paket.lock: cannot read the line \"A (1.0)\" on line 3"
        )
    );
}

#[test]
fn a_malformed_julia_manifest_is_named_with_its_line() {
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem: Ecosystem::Julia,
        locks: vec!["app/Manifest.toml".to_owned()],
        manifests: Vec::new(),
        name: "app_julia".to_owned(),
        repository: None,
        unread: None,
    };
    let locks = vec![(
        "app/Manifest.toml".to_owned(),
        "manifest_format = \"2.0\"\n[[deps.A]]\nversion = \"1.0.0\"\n".to_owned(),
    )];
    let message = parse_locked_for_configured(Path::new("/ws"), &set, &locks)
        .err()
        .map(|error| error.to_string());
    assert_eq!(
        message.as_deref(),
        Some("could not parse app/Manifest.toml: invalid lock: A has no uuid on line 2")
    );
}

#[test]
fn a_malformed_opam_locked_file_is_named_with_its_line() {
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem: Ecosystem::Opam,
        locks: vec!["app/app.opam.locked".to_owned()],
        manifests: Vec::new(),
        name: "app_opam".to_owned(),
        repository: None,
        unread: None,
    };
    let locks = vec![(
        "app/app.opam.locked".to_owned(),
        "depends: [\n  \"a\" {= \"1\"}} \"b\" {= \"2\"}\n]\n".to_owned(),
    )];
    let message = parse_locked_for_configured(Path::new("/ws"), &set, &locks)
        .err()
        .map(|error| error.to_string());
    assert_eq!(
        message.as_deref(),
        Some(
            "could not parse app/app.opam.locked: invalid opam.locked: has an unexpected } on line 2"
        )
    );
}

#[test]
fn a_malformed_package_resolved_is_named_with_its_line() {
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem: Ecosystem::SwiftPm,
        locks: vec!["app/Package.resolved".to_owned()],
        manifests: Vec::new(),
        name: "app_swift".to_owned(),
        repository: None,
        unread: None,
    };
    let locks = vec![(
        "app/Package.resolved".to_owned(),
        "{\n  \"pins\": [\n    {\"identity\": \"a\"}\n  ],\n  \"version\": 3\n}\n".to_owned(),
    )];
    let message = parse_locked_for_configured(Path::new("/ws"), &set, &locks)
        .err()
        .map(|error| error.to_string());
    assert_eq!(
        message.as_deref(),
        Some("could not parse app/Package.resolved: invalid lock: missing field `kind` on line 3")
    );
}

#[test]
fn stack_lock_hackage_entries_are_audited() {
    let text = "# This file was autogenerated by Stack.\n\
                packages:\n\
                - completed:\n    hackage: aeson-2.1.0.0@sha256:ab,100\n    pantry-tree:\n      sha256: cd\n      size: 443\n  original:\n    hackage: aeson-2.1.0.0\n\
                snapshots:\n\
                - completed:\n    sha256: ef\n    size: 726103\n    url: https://example.invalid/lts/24/15.yaml\n  original: lts-24.15\n";
    assert_eq!(
        locked_names(Ecosystem::Cabal, "app/stack.yaml.lock", text),
        [("aeson".to_owned(), "2.1.0.0".to_owned())]
    );
}

#[test]
fn zig_locks_name_their_packages() {
    let lock = r#"{"schema": 1, "packages": [{"name": "clap", "version": "0.10.0"}]}"#;
    assert_eq!(
        locked_names(Ecosystem::Zig, "native/zig.lock.json", lock),
        [("clap".to_owned(), "0.10.0".to_owned())]
    );
}

#[test]
fn the_tool_cquery_carries_the_shared_settings_and_ends_with_the_label() {
    let recorder = Recorder(RefCell::new(Vec::new()));
    let bazel = QueryBazel {
        query_runner: &recorder,
        workspace: Path::new("."),
        startup: &[],
    };
    let _files = bazel.cquery_files("//t:tool", &[]).expect("cquery");
    let calls = recorder.0.borrow();
    let argv = &calls[0];
    for setting in plan::shared_settings("cquery") {
        assert!(argv.contains(&setting), "{setting}");
    }
    assert_eq!(argv.last().map(String::as_str), Some("//t:tool"));
}

#[test]
fn no_sets_hint_lists_every_rust_triple() {
    let hint = no_dependency_sets();
    for triple in dx_platforms::RUST_TRIPLES {
        assert!(hint.contains(&format!("\"{triple}\",")), "{triple}: {hint}");
    }
}

#[test]
fn bazel_input_problems_name_the_file_they_are_in() {
    let include = "include(\"//tools:deps.MODULE.bazel\")\n";
    let bare_override = "\ngit_override(module_name = \"rules_bar\", remote = \"r\")\n";
    let place = |file: &str, line| Some(Location::new(file).with_line(line));
    let empty_lock = "{\"lockFileVersion\": 31, \"registryFileHashes\": {}}";
    for (dir, module, included, lock, want) in [
        (
            "",
            bare_override,
            None,
            empty_lock,
            place("MODULE.bazel", Some(2)),
        ),
        (
            "app/",
            bare_override,
            None,
            empty_lock,
            place("app/MODULE.bazel", Some(2)),
        ),
        (
            "app/",
            include,
            Some(bare_override),
            empty_lock,
            place("app/tools/deps.MODULE.bazel", Some(2)),
        ),
        (
            "app/",
            include,
            None,
            empty_lock,
            place("app/tools/deps.MODULE.bazel", None),
        ),
        (
            "app/",
            "",
            None,
            "{\n  broken",
            place("app/MODULE.bazel.lock", Some(2)),
        ),
    ] {
        let scratch = tempdir("audit-bazel-places");
        let root = scratch.path();
        let files = [
            ("MODULE.bazel", Some(module)),
            ("MODULE.bazel.lock", Some(lock)),
            ("tools/deps.MODULE.bazel", included),
        ];
        for (rel, text) in files {
            if let Some(text) = text {
                dx_test_scratch::write(root, &format!("{dir}{rel}"), text).expect("write");
            }
        }
        let set = bazel_set(
            vec![format!("{dir}MODULE.bazel")],
            vec![format!("{dir}MODULE.bazel.lock")],
        );
        let error = bazel_inputs_for_configured(root, &set).expect_err(module);
        let located = DxError::from(&error);
        assert_eq!(located.location(), want.as_ref(), "{dir}{module}: {error}");
    }
}

#[test]
fn a_bazel_set_without_a_lock_names_the_set_and_no_file() {
    let set = bazel_set(vec!["MODULE.bazel".to_owned()], Vec::new());
    let error = bazel_inputs_for_configured(Path::new(""), &set).expect_err("no lock");
    assert!(error.to_string().contains("MODULE.bazel.lock"), "{error}");
    assert_eq!(DxError::from(&error).location(), None);
}

fn bazel_set(manifests: Vec<String>, locks: Vec<String>) -> ResolvedSet {
    ResolvedSet {
        dir: String::new(),
        ecosystem: Ecosystem::Bazel,
        locks,
        manifests,
        name: "bazel".to_owned(),
        repository: None,
        unread: None,
    }
}
