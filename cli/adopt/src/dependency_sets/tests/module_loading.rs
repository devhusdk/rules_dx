use super::{NPM_EXT, UV_EXT, discovered, found};
use crate::dependency_sets::validation::hub_set;
use crate::dependency_sets::{DependencySetsError, Ecosystem, MODULE_BAZEL, load};
use dx_error::Location;
use dx_testing::cli::strings;
use std::fs;

#[test]
fn included_module_files_are_followed() {
    let module = "include(\"//tools:deps.MODULE.bazel\")\n";
    let included = format!(
        "{NPM_EXT}npm.npm_translate_lock(name = \"tools\", pnpm_lock = \"//tools:pnpm-lock.yaml\")\n"
    );
    let registry = found(module, &[("tools/deps.MODULE.bazel", &included)]);
    assert_eq!(registry.names(), vec!["tools"]);
    let computed = format!("{NPM_EXT}npm.npm_translate_lock(name = NAME)\n");
    let error = discovered(module, &[("tools/deps.MODULE.bazel", &computed)])
        .expect_err("computed hub name");
    assert_eq!(
        error.location(),
        Some(Location::new("tools/deps.MODULE.bazel").with_line(Some(2)))
    );
}

#[test]
fn a_module_without_hubs_is_not_a_registry() {
    assert_eq!(discovered("module(name = \"x\")\n", &[]), Ok(None));
}

#[test]
fn hub_problems_fail_closed() {
    let duplicate = format!(
        "{UV_EXT}uv.project(hub_name = \"pypi\", lock = \"//a/api:uv.lock\", pyproject = \"//a/api:pyproject.toml\")\nuv.project(hub_name = \"pypi\", lock = \"//b/api:uv.lock\", pyproject = \"//b/api:pyproject.toml\")\n"
    );
    let twice = discovered(&duplicate, &[]).expect_err("one name twice");
    assert_eq!(
        twice,
        DependencySetsError::DuplicateName {
            name: "pypi-api".to_owned()
        }
    );
    assert_eq!(twice.location(), Some(Location::new(MODULE_BAZEL)));
    let shared = format!(
        "{NPM_EXT}npm.npm_translate_lock(name = \"a\", pnpm_lock = \"//:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"b\", pnpm_lock = \"//:pnpm-lock.yaml\")\n"
    );
    assert!(matches!(
        discovered(&shared, &[]),
        Err(DependencySetsError::ConflictingOwnership {
            names: _names,
            path: _path
        })
    ));
    let computed = format!("{NPM_EXT}npm.npm_translate_lock(name = NAME)\n");
    assert!(matches!(
        discovered(&computed, &[]),
        Err(DependencySetsError::Module { detail: _detail })
    ));
    assert!(matches!(
        discovered(
            "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\")\n",
            &[]
        ),
        Err(DependencySetsError::Module { detail: _detail })
    ));
}

#[test]
fn load_reads_the_workspace_module() {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-absent-");
    assert_eq!(load(&scratch.path().join("absent")).expect("absent"), None);
    fs::write(
        scratch.path().join(MODULE_BAZEL),
        "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//:go.mod\")\n",
    )
    .expect("module");
    let registry = load(scratch.path()).expect("loads").expect("registry");
    assert_eq!(registry.names(), vec!["go"]);
}

#[test]
fn names_and_repositories_must_be_plain() {
    for bad in ["", "a:b", "_a", "a b", "@a"] {
        assert_eq!(
            hub_set(
                bad,
                Ecosystem::Uv,
                strings(&["a/pyproject.toml"]),
                strings(&["a/uv.lock"])
            ),
            Err(DependencySetsError::InvalidName {
                name: bad.to_owned()
            }),
            "{bad}"
        );
    }
    assert_eq!(
        hub_set(
            "1crates",
            Ecosystem::Cargo,
            strings(&["a/Cargo.toml"]),
            strings(&["a/Cargo.lock"])
        ),
        Err(DependencySetsError::InvalidRepository {
            name: "1crates".to_owned(),
            repository: "1crates".to_owned(),
        })
    );
    let _ok_a = hub_set(
        "Crate_index.v2-x",
        Ecosystem::Cargo,
        strings(&["a/Cargo.toml"]),
        strings(&["a/Cargo.lock"]),
    )
    .unwrap();
    for bad in [
        "../up/pyproject.toml",
        "a/../../pyproject.toml",
        "/abs/pyproject.toml",
    ] {
        assert!(
            matches!(
                hub_set("a", Ecosystem::Uv, strings(&[bad]), strings(&["a/uv.lock"])),
                Err(DependencySetsError::EscapingPath {
                    name: _name,
                    path: _path
                })
            ),
            "{bad}"
        );
    }
}
