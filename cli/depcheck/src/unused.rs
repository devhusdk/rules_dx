use crate::DepcheckError;
use crate::consistency;
use crate::ecosystem::{
    ansible, bicep, cc, go, haskell, js, jvm, manifest_json, manifest_text, rust, terraform,
};
use crate::entry::entry_lines;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_ecosystems::{Ecosystem, Language};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredDep {
    pub features: bool,
    pub hub: String,
    pub line: usize,
    pub name: String,
    pub origin: Origin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Indirect,
    Path,
    Registry,
    Toolchain,
    Workspace,
}

fn declaration_line(eco: Language, manifest: &Path, text: &str, raw: &str) -> usize {
    let parse = |mutated: &str| {
        let deps = consistency::own_deps(eco, manifest, mutated).ok()?;
        Some(deps.into_values().map(|dep| (dep.raw, ())).collect())
    };
    entry_lines(text, raw, &parse).first().copied().unwrap_or(0)
}

#[inline]
pub fn declared(eco: Language, manifest: &Path) -> Result<Vec<DeclaredDep>, DepcheckError> {
    let text = manifest_text(manifest)?;
    let deps = consistency::own_deps(eco, manifest, &text)?;
    let featured = match eco {
        Language::Rust => {
            rust::featured(&toml::from_str(&text).map_err(DepcheckError::manifest_toml(&text))?)
        }
        _ => BTreeSet::new(),
    };
    let origins = match eco {
        Language::Rust => {
            rust::origins(&toml::from_str(&text).map_err(DepcheckError::manifest_toml(&text))?)
        }
        Language::Go => go::origins(&text)?,
        Language::Haskell => deps
            .keys()
            .filter(|name| haskell::ships_with_ghc(name))
            .map(|name| (name.clone(), Origin::Toolchain))
            .collect(),
        _ => BTreeMap::new(),
    };
    let mut out = Vec::new();
    for (key, info) in &deps {
        let line = declaration_line(eco, manifest, &text, &info.raw);
        let hub = if info.package.is_empty() {
            info.raw.clone()
        } else {
            info.package.clone()
        };
        out.push(DeclaredDep {
            features: featured.contains(key),
            name: info.raw.clone(),
            hub,
            line,
            origin: origins.get(key).copied().unwrap_or(Origin::Registry),
        });
    }
    Ok(out)
}

#[inline]
pub fn declares_any(ecosystem: Ecosystem, manifest: &Path) -> Result<bool, DepcheckError> {
    match ecosystem {
        Ecosystem::Bicep => return bicep::declares(manifest),
        Ecosystem::Cargo => return rust::declares(manifest),
        Ecosystem::Terraform => return terraform::declares(manifest),
        Ecosystem::Maven => return jvm::declares(manifest),
        Ecosystem::Ansible if ansible::declares_roles(manifest)? => return Ok(true),
        _ => {}
    }
    let mut parsed = false;
    for language in Language::ALL {
        if !language.ecosystems().contains(&ecosystem) {
            continue;
        }
        parsed = true;
        let deps = consistency::load_manifest(language, manifest)?;
        if deps.iter().any(|(name, dep)| match ecosystem {
            Ecosystem::Npm => !dep.peer && !js::is_local(&dep.spec),
            Ecosystem::Cabal => !haskell::ships_with_ghc(name),
            _ => !dep.peer,
        }) {
            return Ok(true);
        }
    }
    if parsed {
        Ok(false)
    } else {
        Err(DepcheckError::UnknownEcosystem(ecosystem.name().to_owned()))
    }
}

#[inline]
pub fn declares_unmanaged(registry: &str, manifest: &Path) -> Result<bool, DepcheckError> {
    if Ecosystem::Cabal.advisory_family() == Some(registry) {
        return declares_any(Ecosystem::Cabal, manifest);
    }
    if registry == cc::VCPKG {
        return cc::vcpkg_declares(manifest);
    }
    let text = manifest_text(manifest)?;
    Ok(text
        .lines()
        .map(str::trim)
        .any(|line| !line.is_empty() && !line.starts_with('#')))
}

#[inline]
pub fn declares_roles(manifest: &Path) -> Result<bool, DepcheckError> {
    ansible::declares_roles(manifest)
}

#[inline]
pub fn may_run_commands(ecosystem: Ecosystem, manifest: &Path) -> Result<bool, DepcheckError> {
    let settings: &[&[&str]] = match ecosystem {
        Ecosystem::Npm => &[&["scripts"]],
        Ecosystem::Composer => &[&["scripts"], &["config", "allow-plugins"]],
        _ => return Ok(false),
    };
    let data = manifest_json(&manifest_text(manifest)?)?;
    Ok(settings.iter().any(|path| {
        let found = path.iter().try_fold(&data, |value, field| value.get(field));
        found.is_some_and(|value| match *value {
            Value::Object(ref entries) => !entries.is_empty(),
            Value::Bool(allowed) => allowed,
            _ => false,
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write_file;

    #[test]
    fn an_ecosystem_without_a_parser_is_an_error() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        write_file(dir.path(), "MODULE.bazel", "");
        let error = declares_any(Ecosystem::Bazel, &dir.path().join("MODULE.bazel"))
            .expect_err("no parser");
        assert_eq!(error.to_string(), "unknown ecosystem: bazel");
    }

    #[test]
    fn a_peer_dependency_is_not_declared() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        let package_json = Ecosystem::Npm.manifest_name();
        write_file(
            dir.path(),
            package_json,
            "{\"dependencies\": {\"vue\": \"^3\"}, \"peerDependencies\": {\"react\": \">=16\"}}",
        );
        let manifest = dir.path().join(package_json);
        let got = declared(Language::Js, &manifest).expect("declared");
        let names: Vec<&str> = got.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["vue"]);
    }

    fn cargo_toml() -> &'static str {
        Ecosystem::Cargo.manifest_name()
    }

    #[test]
    fn declared_uses_the_lock_name() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        write_file(
            dir.path(),
            cargo_toml(),
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nre = { package = \"regex\", version = \"1\" }\n",
        );
        let manifest = dir.path().join(cargo_toml());
        let got = declared(Language::Rust, &manifest).expect("declared");
        let hubs: Vec<(&str, &str)> = got
            .iter()
            .map(|item| (item.name.as_str(), item.hub.as_str()))
            .collect();
        assert_eq!(hubs, vec![("re", "regex"), ("serde", "serde")]);
    }

    #[test]
    fn a_crate_says_where_it_comes_from() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        write_file(
            dir.path(),
            cargo_toml(),
            "[dependencies]\nserde = \"1\"\nnear = { path = \"../near\" }\nshared = { workspace = true }\n\n[target.'cfg(unix)'.dev-dependencies]\nunix-near = { path = \"../unix\", version = \"1\" }\n",
        );
        let got = declared(Language::Rust, &dir.path().join(cargo_toml())).expect("declared");
        let origins: Vec<(&str, Origin)> = got
            .iter()
            .map(|item| (item.name.as_str(), item.origin))
            .collect();
        assert_eq!(
            origins,
            [
                ("near", Origin::Path),
                ("serde", Origin::Registry),
                ("shared", Origin::Workspace),
                ("unix-near", Origin::Path),
            ]
        );
    }

    #[test]
    fn a_workspace_crate_says_its_package_and_whether_it_is_a_path() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        write_file(
            dir.path(),
            cargo_toml(),
            "[workspace.dependencies]\nnear = { path = \"near\" }\nre = { package = \"regex\", version = \"1\" }\n",
        );
        let got = rust::workspace_crates(&dir.path().join(cargo_toml())).expect("workspace");
        let crates: Vec<(&str, &str, bool)> = got
            .iter()
            .map(|(name, item)| (name.as_str(), item.package.as_str(), item.is_path))
            .collect();
        assert_eq!(crates, [("near", "near", true), ("re", "regex", false)]);
    }

    #[test]
    fn a_dependency_says_its_line_and_whether_the_manifest_asks_for_it() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        for (language, file, text, want) in [
            (
                Language::Go,
                Ecosystem::Go.manifest_name(),
                "module x\n\ngo 1.25\n\nrequire example.com/a v1.0.0\nrequire example.com/b v1.0.0 // indirect\nrequire example.com/tool v1.0.0\n\ntool example.com/tool/cmd\n",
                [
                    ("example.com/a", 5, Origin::Registry),
                    ("example.com/b", 6, Origin::Indirect),
                    ("example.com/tool", 7, Origin::Indirect),
                ],
            ),
            (
                Language::Haskell,
                "x.cabal",
                "cabal-version: 3.0\nname: x\nversion: 1\nlibrary\n  build-depends:\n    aeson,\n    bytestring,\n    text\n",
                [
                    ("aeson", 6, Origin::Registry),
                    ("bytestring", 7, Origin::Toolchain),
                    ("text", 8, Origin::Toolchain),
                ],
            ),
        ] {
            write_file(dir.path(), file, text);
            let got = declared(language, &dir.path().join(file)).expect(file);
            let found: Vec<_> = got
                .iter()
                .map(|dep| (dep.name.as_str(), dep.line, dep.origin))
                .collect();
            assert_eq!(found, want, "{file}");
        }
    }

    #[test]
    fn a_manifest_says_whether_a_script_or_plugin_may_run() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        for (ecosystem, text, want) in [
            (Ecosystem::Npm, r#"{"scripts": {"lint": "eslint"}}"#, true),
            (Ecosystem::Npm, r#"{"scripts": {}}"#, false),
            (Ecosystem::Npm, "{}", false),
            (
                Ecosystem::Composer,
                r#"{"scripts": {"t": "phpunit"}}"#,
                true,
            ),
            (
                Ecosystem::Composer,
                r#"{"config": {"allow-plugins": {"a/b": true}}}"#,
                true,
            ),
            (
                Ecosystem::Composer,
                r#"{"config": {"allow-plugins": true}}"#,
                true,
            ),
            (
                Ecosystem::Composer,
                r#"{"config": {"sort-packages": true}}"#,
                false,
            ),
        ] {
            write_file(dir.path(), ecosystem.manifest_name(), text);
            let path = dir.path().join(ecosystem.manifest_name());
            assert_eq!(
                may_run_commands(ecosystem, &path).expect(text),
                want,
                "{text}"
            );
        }
        assert!(
            !may_run_commands(Ecosystem::Cargo, &dir.path().join("absent")).expect("no scripts")
        );
    }
}
