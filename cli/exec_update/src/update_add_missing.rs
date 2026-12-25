use super::update_unused::{self, Missing, Via};
use alloc::collections::BTreeMap;
use core::slice;
use dx_adopt::dependency_sets::{Ecosystem, ResolvedTarget, Selection};
use dx_error::DxError;
use dx_exec_audit::package_origins;
use dx_plan::resolve::QueryRunner;
use dx_update::discover::{Fetch, cargo, npm, pypi, ruby};
use dx_update::edit::{AddError, AddRequest, ConfiguredKind, UpdateRequest};
use std::fs;
use std::path::Path;

#[derive(Debug)]
pub(super) struct Added {
    pub manifest: String,
    pub name: String,
    pub set: String,
    pub version: String,
}

const fn kind_of(ecosystem: Ecosystem) -> Option<ConfiguredKind> {
    match ecosystem {
        Ecosystem::Cargo => Some(ConfiguredKind::Cargo),
        Ecosystem::Npm => Some(ConfiguredKind::Npm),
        Ecosystem::Uv => Some(ConfiguredKind::Uv),
        Ecosystem::Ruby => Some(ConfiguredKind::Ruby),
        Ecosystem::Bazel
        | Ecosystem::PowerShell
        | Ecosystem::Maven
        | Ecosystem::Nuget
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => None,
    }
}

fn latest(ecosystem: Ecosystem, name: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    match ecosystem {
        Ecosystem::Cargo => cargo::latest_stable(name, cargo::DEFAULT_BASE, fetch),
        Ecosystem::Npm => npm::latest_stable(name, npm::DEFAULT_BASE, fetch),
        Ecosystem::Uv => pypi::latest_stable(name, pypi::DEFAULT_BASE, fetch),
        Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Maven
        | Ecosystem::Nuget
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => ruby::latest_stable(name, ruby::DEFAULT_BASE, fetch),
    }
}

fn manifest_for<'input>(manifests: &'input [String], file: &str) -> Option<&'input String> {
    manifests
        .iter()
        .filter(|manifest| {
            let dir = manifest.rsplit_once('/').map_or("", |(dir, _)| dir);
            dir.is_empty() || file == dir || file.starts_with(&format!("{dir}/"))
        })
        .max_by_key(|manifest| manifest.len())
        .or_else(|| manifests.first())
}

fn plan(
    target: &ResolvedTarget,
    item: &Missing,
    kind: ConfiguredKind,
    texts: &mut BTreeMap<String, String>,
    workspace: &Path,
    fetch: &dyn Fetch,
    named: bool,
) -> Result<Option<Added>, DxError> {
    let set = &target.set;
    let near = match item.via {
        Via::Import {
            ref file,
            line: _line,
        } => file.as_str(),
        Via::Label(ref label) => label
            .trim_start_matches('/')
            .split(':')
            .next()
            .unwrap_or_default(),
    };
    let manifest = manifest_for(&set.manifests, near)
        .ok_or_else(|| DxError::failure("the set has no manifest"))?
        .clone();
    if !texts.contains_key(&manifest) {
        let text = fs::read_to_string(workspace.join(&manifest))
            .map_err(|error| DxError::from_io(format!("{manifest}: {error}"), &error))?;
        let _unused1 = texts.insert(manifest.clone(), text);
    }
    let request_for = |version: &str| {
        UpdateRequest::parse_configured_set(
            kind,
            &set.name,
            slice::from_ref(&manifest),
            set.repository.as_deref(),
            &format!("{}:{}", set.name, item.name),
            version,
        )
        .map(|update| AddRequest::from_request(&update))
        .map_err(|error| DxError::failure(error.to_string()))
    };
    match request_for("0.0.0")?.plan_insert(&texts[&manifest]) {
        Err(AddError::Declared {
            manifest: _manifest,
            selector: _selector,
        }) => return Ok(None),
        Err(_) if named => return Ok(None),
        Err(error) => return Err(DxError::failure(error.to_string())),
        Ok(_) => {}
    }
    let origins = package_origins(workspace, set).map_err(|error| DxError::from(&error))?;
    if let Some(reason) = origins.withheld(&item.name) {
        return Err(DxError::failure(reason));
    }
    let version = latest(set.ecosystem, &item.name, fetch)?;
    let inserted = request_for(&version)?
        .plan_insert(&texts[&manifest])
        .map_err(|error| DxError::failure(error.to_string()))?;
    let _unused2 = texts.insert(manifest.clone(), inserted);
    Ok(Some(Added {
        set: set.name.clone(),
        name: item.name.clone(),
        version,
        manifest,
    }))
}

pub(super) fn add_missing(
    workspace: &Path,
    resolved: &[ResolvedTarget],
    fetch: &dyn Fetch,
    query: &dyn QueryRunner,
    startup: &[String],
) -> Result<Vec<Added>, DxError> {
    let items = update_unused::find_missing(workspace, resolved, query, startup)?;
    declare(workspace, resolved, items, fetch, false)
}

pub(super) fn add_named(
    workspace: &Path,
    resolved: &[ResolvedTarget],
    fetch: &dyn Fetch,
) -> Result<Vec<Added>, DxError> {
    let mut items = Vec::new();
    for target in resolved {
        if let Selection::Packages(ref names) = target.request {
            for name in names {
                items.push(Missing {
                    set: target.set.name.clone(),
                    name: name.clone(),
                    via: Via::Label(String::new()),
                });
            }
        }
    }
    declare(workspace, resolved, items, fetch, true)
}

fn declare(
    workspace: &Path,
    resolved: &[ResolvedTarget],
    items: Vec<Missing>,
    fetch: &dyn Fetch,
    named: bool,
) -> Result<Vec<Added>, DxError> {
    let mut texts = BTreeMap::new();
    let mut added = Vec::new();
    let mut failures = Vec::new();
    for item in items {
        let Some(target) = resolved.iter().find(|target| target.set.name == item.set) else {
            continue;
        };
        let Some(kind) = kind_of(target.set.ecosystem) else {
            continue;
        };
        match plan(target, &item, kind, &mut texts, workspace, fetch, named) {
            Ok(Some(done)) => added.push(done),
            Ok(None) => {}
            Err(reason) => failures.push(format!("{}:{} ({reason})", item.set, item.name)),
        }
    }
    let mut pending = Vec::new();
    for manifest in added.iter().map(|done| &done.manifest) {
        if let Some(text) = texts.get(manifest) {
            pending.push((workspace.join(manifest), text.as_bytes(), manifest));
        }
    }
    let batch: Vec<(&Path, &[u8])> = pending
        .iter()
        .map(|(path, bytes, _)| (path.as_path(), *bytes))
        .collect();
    dx_atomic_fs::write_atomic_all(&batch).map_err(|(path, error)| {
        let manifest = pending
            .iter()
            .find(|(candidate, _, _)| *candidate == path)
            .map_or_else(|| path.display().to_string(), |&(_, _, name)| name.clone());
        DxError::from_io(format!("{manifest}: {error}"), &error)
    })?;
    if failures.is_empty() {
        return Ok(added);
    }
    let written: Vec<String> = added
        .iter()
        .map(|done| {
            format!(
                "; added {}:{} {} to {}",
                done.set, done.name, done.version, done.manifest
            )
        })
        .collect();
    Err(DxError::failure(format!(
        "failed to add missing dependencies: {}{}",
        failures.join(", "),
        written.concat()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_env::NoBazel;
    use dx_adopt::dependency_sets::{DependencySet, ResolvedSet};
    use dx_test_scratch::write_file;

    fn target(set: &str, ecosystem: Ecosystem, manifest: &str, lock: &str) -> ResolvedTarget {
        ResolvedTarget {
            set: ResolvedSet::of(&DependencySet {
                name: set.to_owned(),
                ecosystem,
                manifests: vec![manifest.to_owned()],
                locks: vec![lock.to_owned()],
                scopes: Vec::new(),
                repository: None,
                unread: None,
            }),
            request: Selection::Full,
        }
    }

    fn registry(url: &str) -> Result<String, DxError> {
        if url.ends_with("/re/ge/regex") {
            Ok("{\"vers\":\"1.5.0\",\"yanked\":false}\n{\"vers\":\"2.0.0-rc.1\",\"yanked\":false}\n".to_owned())
        } else if url.ends_with("/left-pad") {
            Ok("{\"dist-tags\":{\"latest\":\"1.3.0\"}}".to_owned())
        } else {
            Err(DxError::failure(format!("unexpected {url}")))
        }
    }

    #[test]
    fn a_package_directory_matches_the_manifest_beside_its_build_file() {
        let cargo = Ecosystem::Cargo.manifest_name();
        let manifests = vec![format!("a/{cargo}"), format!("b/{cargo}")];
        assert_eq!(
            manifest_for(&manifests, "b").unwrap(),
            format!("b/{cargo}").as_str()
        );
        assert_eq!(
            manifest_for(&manifests, "b/src/lib.rs").unwrap(),
            format!("b/{cargo}").as_str()
        );
        assert_eq!(
            manifest_for(&manifests, "ab").unwrap(),
            format!("a/{cargo}").as_str()
        );
    }

    #[test]
    fn declares_the_latest_stable_version_of_each_missing_package() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let cargo = Ecosystem::Cargo.manifest_name();
        let cargo_lock = Ecosystem::Cargo.lockfiles()[0].as_str();
        let npm_manifest = Ecosystem::Npm.manifest_name();
        let npm_lock = Ecosystem::Npm.lockfiles()[0].as_str();
        write_file(
            root,
            &format!("rs/{cargo}"),
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\n",
        );
        write_file(
            root,
            "rs/src/lib.rs",
            "use serde::Serialize;\nuse regex::Regex;\n",
        );
        write_file(
            root,
            &format!("rs/{cargo_lock}"),
            "[[package]]\nname = \"regex\"\nversion = \"1.5.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
        );
        write_file(
            root,
            &format!("web/{npm_manifest}"),
            "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n",
        );
        write_file(
            root,
            "web/index.js",
            "import pad from 'left-pad';\nimport React from 'react';\n",
        );
        write_file(
            root,
            &format!("web/{npm_lock}"),
            "lockfileVersion: '9.0'\n\npackages:\n\n  left-pad@1.3.0:\n    resolution: {integrity: sha512-x}\n\n  react@18.0.0:\n    resolution: {integrity: sha512-y}\n",
        );
        let resolved = [
            target(
                "crates",
                Ecosystem::Cargo,
                &format!("rs/{cargo}"),
                &format!("rs/{cargo_lock}"),
            ),
            target(
                "npm",
                Ecosystem::Npm,
                &format!("web/{npm_manifest}"),
                &format!("web/{npm_lock}"),
            ),
        ];
        let added = add_missing(root, &resolved, &registry, &NoBazel, &[]).expect("added");
        let names: Vec<_> = added
            .iter()
            .map(|left_value| {
                format!(
                    "{} {} {}",
                    left_value.set, left_value.name, left_value.version
                )
            })
            .collect();
        assert_eq!(names, ["crates regex 1.5.0", "npm left-pad 1.3.0"]);
        let cargo_owned = fs::read_to_string(root.join(format!("rs/{cargo}"))).unwrap();
        assert!(cargo_owned.contains("regex = \"1.5.0\""), "{cargo_owned}");
        let npm = fs::read_to_string(root.join(format!("web/{npm_manifest}"))).unwrap();
        assert!(npm.contains("\"left-pad\": \"1.3.0\""), "{npm}");
        assert!(
            update_unused::find_missing(root, &resolved, &NoBazel, &[])
                .expect("hubs")
                .is_empty(),
            "{:?}",
            update_unused::find_missing(root, &resolved, &NoBazel, &[]).expect("hubs")
        );
        assert!(
            add_missing(root, &resolved, &registry, &NoBazel, &[])
                .expect("again")
                .is_empty()
        );
    }

    #[test]
    fn a_missing_package_from_a_private_registry_is_not_looked_up() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = Ecosystem::Cargo.manifest_name();
        let lock = Ecosystem::Cargo.lockfiles()[0].as_str();
        write_file(
            root,
            manifest,
            "[package]\nname = \"x\"\n\n[dependencies]\n",
        );
        write_file(root, "src/lib.rs", "use own_crate::Thing;\n");
        write_file(
            root,
            lock,
            "[[package]]\nname = \"own-crate\"\nversion = \"1.5.0\"\nsource = \"sparse+https://own.example.com/index/\"\n",
        );
        let mut resolved = [target("crates", Ecosystem::Cargo, manifest, lock)];
        let fetch = |url: &str| -> Result<String, DxError> { panic!("looked up {url}") };
        let missing = add_missing(root, &resolved, &fetch, &NoBazel, &[]);
        resolved[0].request = Selection::Packages(vec!["own_crate".to_owned()]);
        let named = add_named(root, &resolved, &fetch);
        for result in [missing, named] {
            let error = result.expect_err("private");
            assert!(
                error
                    .message()
                    .contains("the private registry https://own.example.com"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_named_package_is_declared_at_its_latest_version_unless_it_already_is() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let npm_manifest = Ecosystem::Npm.manifest_name();
        let npm_lock = Ecosystem::Npm.lockfiles()[0].as_str();
        write_file(
            root,
            &format!("web/{npm_manifest}"),
            "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n",
        );
        let mut resolved = [target(
            "npm",
            Ecosystem::Npm,
            &format!("web/{npm_manifest}"),
            &format!("web/{npm_lock}"),
        )];
        resolved[0].request = Selection::Packages(vec!["left-pad".to_owned(), "react".to_owned()]);
        let no_network = |url: &str| -> Result<String, DxError> {
            if url.ends_with("/react") {
                Err(DxError::failure("declared packages are not looked up"))
            } else {
                registry(url)
            }
        };
        let added = add_named(root, &resolved, &no_network).expect("added");
        let names: Vec<_> = added
            .iter()
            .map(|left_value| format!("{} {}", left_value.name, left_value.version))
            .collect();
        assert_eq!(names, ["left-pad 1.3.0"]);
        let npm = fs::read_to_string(root.join(format!("web/{npm_manifest}"))).unwrap();
        assert!(npm.contains("\"left-pad\": \"1.3.0\""), "{npm}");
        assert!(npm.contains("\"react\": \"18.0.0\""), "{npm}");
    }

    #[test]
    fn a_failed_lookup_is_reported_and_the_others_are_still_written() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let npm_manifest = Ecosystem::Npm.manifest_name();
        let npm_lock = Ecosystem::Npm.lockfiles()[0].as_str();
        write_file(
            root,
            &format!("web/{npm_manifest}"),
            "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n",
        );
        write_file(
            root,
            "web/index.js",
            "import pad from 'left-pad';\nimport z from 'zzz';\n",
        );
        write_file(
            root,
            &format!("web/{npm_lock}"),
            "lockfileVersion: '9.0'\n\npackages:\n\n  left-pad@1.3.0:\n    resolution: {integrity: sha512-x}\n\n  zzz@1.0.0:\n    resolution: {integrity: sha512-y}\n",
        );
        let resolved = [target(
            "npm",
            Ecosystem::Npm,
            &format!("web/{npm_manifest}"),
            &format!("web/{npm_lock}"),
        )];
        let error = add_missing(root, &resolved, &registry, &NoBazel, &[]).expect_err("zzz fails");
        assert!(error.message().contains("npm:zzz"), "{error}");
        assert!(
            error
                .message()
                .contains(&format!("; added npm:left-pad 1.3.0 to web/{npm_manifest}")),
            "{error}"
        );
        let npm = fs::read_to_string(root.join(format!("web/{npm_manifest}"))).unwrap();
        assert!(npm.contains("\"left-pad\": \"1.3.0\""), "{npm}");
    }
}
