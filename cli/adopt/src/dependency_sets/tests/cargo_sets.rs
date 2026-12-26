use super::{registry, resolve, two_uv};
use crate::dependency_sets::validation::{CARGO_PACKAGE_CHARSET, hub_set};
use crate::dependency_sets::{
    DependencySetsError, Ecosystem, MODULE_BAZEL, Registry, ResolvedSet, Selection,
    cargo_fetch_repository, check_backend_settings,
};
use dx_testing::cli::strings;
use std::fs;

const CARGO_EXT: &str = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\n";

const CARGO_HUBS: &str = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//apps/rs:Cargo.lock\", cargo_toml = \"//apps/rs:Cargo.toml\")\ncrate.from_cargo(name = \"tool_crates\", cargo_lock = \"//tools/rs:Cargo.lock\", cargo_toml = \"//tools/rs:Cargo.toml\")\nuse_repo(crate, \"crates\", \"tool_crates\")\n";

fn cargo_sets() -> Registry {
    registry(&[
        (
            "crates",
            Ecosystem::Cargo,
            &["apps/rs/Cargo.toml"],
            &["apps/rs/Cargo.lock"],
        ),
        (
            "tool_crates",
            Ecosystem::Cargo,
            &["tools/rs/Cargo.toml"],
            &["tools/rs/Cargo.lock"],
        ),
    ])
}

fn cargo_hub_detail(module: &str, set: &ResolvedSet) -> String {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-cargo-hub-");
    fs::write(scratch.path().join(MODULE_BAZEL), module).expect("module");
    match check_backend_settings(scratch.path(), set) {
        Err(DependencySetsError::UnsupportedCargoHub {
            detail,
            name: _name,
            repository: _repository,
        }) => detail.to_string(),
        other => panic!("expected UnsupportedCargoHub, got {other:?}"),
    }
}

#[test]
fn a_module_that_does_not_parse_is_located_for_the_cargo_hub() {
    let registry = cargo_sets();
    let crates = ResolvedSet::of(registry.find("crates").expect("crates"));
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-cargo-hub-");
    fs::write(
        scratch.path().join(MODULE_BAZEL),
        "module(name = \"m\")\nx = = 1\n",
    )
    .expect("module");
    let error = check_backend_settings(scratch.path(), &crates).expect_err("module");
    assert_eq!(
        error.location(),
        Some(dx_error::Location::new(MODULE_BAZEL).with_line(Some(2)))
    );
}

#[test]
fn cargo_hubs_resolve_by_their_visible_name_and_refuse_everything_else() {
    let registry = cargo_sets();
    let crates = ResolvedSet::of(registry.find("crates").expect("crates"));
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-cargo-visible-");
    let hub = |import: &str| {
        format!(
            "{CARGO_EXT}crate.from_cargo(name = \"crates\", cargo_lock = \"//apps/rs:Cargo.lock\", cargo_toml = \"//apps/rs:Cargo.toml\")\n{import}"
        )
    };
    for (import, visible) in [
        ("use_repo(crate, \"crates\")\n", "crates"),
        ("use_repo(crate, deps = \"crates\")\n", "deps"),
    ] {
        fs::write(scratch.path().join(MODULE_BAZEL), hub(import)).expect("module");
        assert_eq!(check_backend_settings(scratch.path(), &crates), Ok(()));
        assert_eq!(
            cargo_fetch_repository(scratch.path(), &crates),
            Ok(Some(visible.to_owned()))
        );
    }
    assert!(cargo_hub_detail(CARGO_EXT, &crates).contains("no crate.from_cargo"));
    assert!(cargo_hub_detail(&hub(""), &crates).contains("use_repo"));
    let two = hub("use_repo(crate, \"crates\")\n").replace(
        "use_repo",
        "crate.from_cargo(name = \"crates\", cargo_lock = \"//apps/rs:Cargo.lock\", cargo_toml = \"//apps/rs:Cargo.toml\")\nuse_repo",
    );
    assert!(cargo_hub_detail(&two, &crates).contains("2 crate.from_cargo"));
    let mismatch =
        hub("use_repo(crate, \"crates\")\n").replace("//apps/rs:Cargo.lock", "//other:Cargo.lock");
    assert!(cargo_hub_detail(&mismatch, &crates).contains("cargo_lock"));
    let tomless =
        hub("use_repo(crate, \"crates\")\n").replace(", cargo_toml = \"//apps/rs:Cargo.toml\"", "");
    assert!(cargo_hub_detail(&tomless, &crates).contains("literal cargo_toml"));
    let mut stray = crates;
    stray.manifests.push("stray/Cargo.toml".to_owned());
    assert!(
        cargo_hub_detail(&hub("use_repo(crate, \"crates\")\n"), &stray)
            .contains("stray/Cargo.toml")
    );
}

#[test]
fn cargo_sets_may_span_directories() {
    let set = hub_set(
        "a",
        Ecosystem::Cargo,
        strings(&["a/Cargo.toml", "b/Cargo.toml"]),
        strings(&["a/Cargo.lock"]),
    )
    .expect("valid");
    assert_eq!(set.manifests, ["a/Cargo.toml", "b/Cargo.toml"]);
}

#[test]
fn cargo_sets_load_with_their_repository() {
    let registry = cargo_sets();
    assert_eq!(registry.names(), vec!["crates", "tool_crates"]);
    let crates = registry.find("crates").expect("crates");
    assert_eq!(crates.ecosystem, Ecosystem::Cargo);
    assert_eq!(crates.repository.as_deref(), Some("crates"));
    let resolved = ResolvedSet::of(crates);
    assert_eq!(resolved.dir, "apps/rs");
    assert_eq!(resolved.repository.as_deref(), Some("crates"));
    assert_eq!(Ecosystem::parse("cargo"), Some(Ecosystem::Cargo));
    assert_eq!(Ecosystem::Cargo.name(), "cargo");
    assert_eq!(Ecosystem::Cargo.manifest_name(), "Cargo.toml");
    assert_eq!(Ecosystem::Cargo.supported_check(), "check");
    assert_eq!(Ecosystem::Cargo.supported_update(), "update");
    assert_eq!(
        Ecosystem::Cargo.supported_operations(),
        "check, update, audit"
    );
    assert_eq!(Ecosystem::Cargo.advisory_family(), Some("cargo"));
    assert!(Ecosystem::Cargo.uses_repository());
    for other in [
        Ecosystem::Uv,
        Ecosystem::Npm,
        Ecosystem::Bazel,
        Ecosystem::Ruby,
        Ecosystem::PowerShell,
    ] {
        assert!(!other.uses_repository(), "{}", other.name());
    }
    let uv = two_uv();
    assert_eq!(uv.find("frontend").expect("frontend").repository, None);
}

#[test]
fn cargo_sets_must_declare_cargo_lock_beside_the_manifest() {
    let registry = cargo_sets();
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-cargo-");
    let workspace = scratch.path().to_path_buf();
    fs::write(workspace.join(MODULE_BAZEL), CARGO_HUBS).expect("module");
    for name in ["crates", "tool_crates"] {
        let set = ResolvedSet::of(registry.find(name).expect("set"));
        assert_eq!(check_backend_settings(&workspace, &set), Ok(()), "{name}");
    }
    let set = ResolvedSet::of(
        &hub_set(
            "a",
            Ecosystem::Cargo,
            strings(&["a/Cargo.toml"]),
            strings(&["a/other.lock"]),
        )
        .expect("valid"),
    );
    assert_eq!(
        check_backend_settings(&workspace, &set),
        Err(DependencySetsError::MissingPinnedLock {
            ecosystem: "cargo",
            name: "a".to_owned(),
            path: "a/Cargo.lock".to_owned(),
        })
    );
}

#[test]
fn cargo_packages_use_the_crate_charset() {
    let registry = cargo_sets();
    for package in ["serde", "serde_json", "tokio-util", "Inflector"] {
        let resolved = resolve(&registry, &[format!("crates:{package}")])
            .unwrap_or_else(|error| panic!("{package}: {error}"));
        assert_eq!(
            resolved[0].request,
            Selection::Packages(vec![package.to_owned()])
        );
    }
    for package in ["serde@1.0.0", "a.b", "a b", "a;rm", "--locked", "_a", "a/b"] {
        assert_eq!(
            resolve(&registry, &[format!("crates:{package}")]),
            Err(DependencySetsError::InvalidPackage {
                package: package.to_owned(),
                reason: CARGO_PACKAGE_CHARSET,
                set: "crates".to_owned(),
            }),
            "{package}"
        );
    }
}

#[test]
fn a_cargo_fetch_repository_is_unknown_only_without_a_module_file_or_a_fitting_hub() {
    let registry = cargo_sets();
    let crates = ResolvedSet::of(registry.find("crates").expect("crates"));
    let manifest = "apps/rs/Cargo.toml";
    let hub = format!(
        "{CARGO_EXT}crate.from_cargo(name = \"crates\", cargo_lock = \"//apps/rs:Cargo.lock\", cargo_toml = \"//apps/rs:Cargo.toml\")\nuse_repo(crate, \"crates\")\n"
    );
    let computed = format!("{CARGO_EXT}crate.from_cargo(name = NAME)\n");
    let package = b"[package]\nname = \"a\"\n".as_slice();
    let cases = [
        ("no module file", None, package, Ok(None)),
        ("no hub", Some(CARGO_EXT.as_bytes()), package, Ok(None)),
        (
            "a hub",
            Some(hub.as_bytes()),
            package,
            Ok(Some("crates".to_owned())),
        ),
        (
            "a broken module file",
            Some(b"crate = = 1\n".as_slice()),
            package,
            Err(Some(MODULE_BAZEL)),
        ),
        (
            "a computed hub",
            Some(computed.as_bytes()),
            package,
            Err(None),
        ),
        (
            "a broken manifest",
            Some(hub.as_bytes()),
            b"[package\n",
            Err(Some(manifest)),
        ),
        (
            "an unreadable manifest",
            Some(hub.as_bytes()),
            b"# caf\xe9\n",
            Err(Some(manifest)),
        ),
    ];
    for (name, module, cargo_toml, want) in cases {
        let scratch = dx_test_scratch::tempdir("dx-dependency-sets-cargo-fetch-");
        let root = scratch.path();
        if let Some(bytes) = module {
            fs::write(root.join(MODULE_BAZEL), bytes).expect(name);
        }
        drop(dx_testing::write_at(root, manifest, cargo_toml));
        match (cargo_fetch_repository(root, &crates), want) {
            (Ok(found), Ok(wanted)) => assert_eq!(found, wanted, "{name}"),
            (Err(error), Err(Some(path))) => {
                assert!(
                    error.to_string().contains(path)
                        || error
                            .location()
                            .is_some_and(|location| location.file() == path),
                    "{name}: {error}"
                );
            }
            (Err(_), Err(None)) => {}
            (found, wanted) => panic!("{name}: {found:?}, not {wanted:?}"),
        }
    }
}
