use crate::DepcheckError;
use crate::consistency;
use crate::dep_key::normalize_dep_key;
use crate::ecosystem::beam::REBAR_CONFIG;
use crate::ecosystem::{ansible, bicep, cc, haskell, js, jvm, manifest_text, powershell, rust};
use crate::entry::entry_lines;
use crate::usage;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_ecosystems::{Ecosystem, Language};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredDep {
    pub hub: String,
    pub line: usize,
    pub name: String,
    pub origin: Origin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Path,
    Registry,
    Workspace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusedDep {
    pub line: usize,
    pub name: String,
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
    let ignored = native_ignores(eco, &text)?;
    let origins = if eco == Language::Rust {
        rust::origins(&toml::from_str(&text).map_err(DepcheckError::manifest_toml(&text))?)
    } else {
        BTreeMap::new()
    };
    let mut out = Vec::new();
    for (key, info) in &deps {
        if ignored.contains(key) {
            continue;
        }
        let line = declaration_line(eco, manifest, &text, &info.raw);
        let hub = if info.package.is_empty() {
            info.raw.clone()
        } else {
            info.package.clone()
        };
        out.push(DeclaredDep {
            name: info.raw.clone(),
            hub,
            line,
            origin: origins.get(key).copied().unwrap_or(Origin::Registry),
        });
    }
    Ok(out)
}

fn reads(language: Language, manifest: &Path) -> bool {
    let is_rebar = manifest
        .file_name()
        .is_some_and(|name| name == REBAR_CONFIG);
    match language {
        Language::Elixir => !is_rebar,
        Language::Erlang => is_rebar,
        _ => true,
    }
}

#[inline]
pub fn declares_any(ecosystem: Ecosystem, manifest: &Path) -> Result<bool, DepcheckError> {
    match ecosystem {
        Ecosystem::Bicep => return bicep::declares(manifest),
        Ecosystem::Cargo => return rust::declares(manifest),
        Ecosystem::Maven => return jvm::declares(manifest),
        Ecosystem::PowerShell => return powershell::declares(manifest),
        Ecosystem::Ansible if ansible::declares_roles(manifest)? => return Ok(true),
        _ => {}
    }
    let mut parsed = false;
    for language in Language::ALL {
        if !language.ecosystems().contains(&ecosystem) || !reads(language, manifest) {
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
pub fn find_unused(
    eco: Language,
    manifest: &Path,
    sources: &Path,
    used: &[String],
) -> Result<Vec<UnusedDep>, DepcheckError> {
    let text = manifest_text(manifest)?;
    let deps = consistency::own_deps(eco, manifest, &text)?;
    let mut ignored: BTreeSet<String> = used
        .iter()
        .map(|name| normalize_dep_key(eco, name))
        .collect();
    ignored.extend(native_ignores(eco, &text)?);
    let names: Vec<String> = deps.keys().cloned().collect();
    let usages = usage::find_usages(eco, sources, &names)?;
    let mut out = Vec::new();
    for (key, info) in &deps {
        let usage = usages.get(key).copied().unwrap_or_default();
        if usage.src || usage.test || usage.build || ignored.contains(key) {
            continue;
        }
        out.push(UnusedDep {
            name: info.raw.clone(),
            line: declaration_line(eco, manifest, &text, &info.raw),
        });
    }
    Ok(out)
}

fn native_ignores(eco: Language, text: &str) -> Result<BTreeSet<String>, DepcheckError> {
    let parse = || toml::from_str::<toml::Value>(text).map_err(DepcheckError::manifest_toml(text));
    let names = match eco {
        Language::Rust => {
            let data = parse()?;
            let mut names = string_list(
                data.get("package")
                    .and_then(|value| value.get("metadata"))
                    .and_then(|value| value.get("cargo-machete"))
                    .and_then(|value| value.get("ignored")),
            );
            names.extend(string_list(
                data.get("workspace")
                    .and_then(|value| value.get("metadata"))
                    .and_then(|value| value.get("cargo-machete"))
                    .and_then(|value| value.get("ignored")),
            ));
            names
        }
        Language::Python => string_list(
            parse()?
                .get("tool")
                .and_then(|value| value.get("deptry"))
                .and_then(|value| value.get("per_rule_ignores"))
                .and_then(|value| value.get("DEP002")),
        ),
        Language::Js
        | Language::Ts
        | Language::Go
        | Language::Java
        | Language::Kotlin
        | Language::Scala
        | Language::Csharp
        | Language::Fsharp
        | Language::Cc
        | Language::Ruby
        | Language::Perl
        | Language::Zig
        | Language::Julia
        | Language::Dart
        | Language::Php
        | Language::Elixir
        | Language::Erlang
        | Language::Fortran
        | Language::Dlang
        | Language::Haskell
        | Language::Swift
        | Language::Powershell
        | Language::Lua
        | Language::Ocaml
        | Language::Ansible => Vec::new(),
    };
    Ok(names
        .iter()
        .map(|name| normalize_dep_key(eco, name))
        .collect())
}

fn string_list(value: Option<&toml::Value>) -> Vec<String> {
    value
        .and_then(|found| found.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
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
    fn a_hex_manifest_is_read_as_the_language_its_name_says() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        let mix = |deps: &str| {
            format!(
                "defmodule A do\n  use Mix.Project\n  def project, do: [app: :a, deps: deps()]\n  defp deps do\n    [{deps}]\n  end\nend\n"
            )
        };
        for (name, text, expected) in [
            (REBAR_CONFIG, "{erl_opts, [debug_info]}.\n", false),
            (REBAR_CONFIG, "{deps, [{cowboy, \"2.12.0\"}]}.\n", true),
            (Ecosystem::Hex.manifest_name(), &mix(""), false),
            (
                Ecosystem::Hex.manifest_name(),
                &mix("{:jason, \"~> 1.4\"}"),
                true,
            ),
        ] {
            write_file(dir.path(), name, text);
            let found = declares_any(Ecosystem::Hex, &dir.path().join(name)).expect(text);
            assert_eq!(found, expected, "{text}");
        }
    }

    #[test]
    fn cargo_machete_ignored_is_not_reported() {
        for scope in ["package", "workspace"] {
            let dir = dx_test_scratch::tempdir("dx-depcheck-");
            write_file(
                dir.path(),
                cargo_toml(),
                &format!(
                    "[{scope}.metadata.cargo-machete]\nignored = [\"cc\"]\n\n[dependencies]\nserde = \"1\"\ncc = \"1\"\n"
                ),
            );
            let manifest = dir.path().join(cargo_toml());
            let found = find_unused(Language::Rust, &manifest, dir.path(), &[]).expect("unused");
            let names: Vec<&str> = found.iter().map(|item| item.name.as_str()).collect();
            assert_eq!(names, vec!["serde"], "{scope}");
            let got = declared(Language::Rust, &manifest).expect("declared");
            assert!(got.iter().all(|item| item.name != "cc"), "{scope}");
        }
    }

    #[test]
    fn a_peer_dependency_is_neither_unused_nor_declared() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        let package_json = Ecosystem::Npm.manifest_name();
        write_file(
            dir.path(),
            package_json,
            "{\"dependencies\": {\"vue\": \"^3\"}, \"peerDependencies\": {\"react\": \">=16\"}}",
        );
        let manifest = dir.path().join(package_json);
        let found = find_unused(Language::Js, &manifest, dir.path(), &[]).expect("unused");
        let unused: Vec<&str> = found.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(unused, ["vue"]);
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
    fn deptry_dep002_ignore_is_not_reported() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        write_file(
            dir.path(),
            pyproject(),
            "[project]\nname = \"x\"\nversion = \"1\"\ndependencies = [\"Requests>=2\", \"attrs>=1\"]\n\n[tool.deptry.per_rule_ignores]\nDEP002 = [\"requests\"]\n",
        );
        let manifest = dir.path().join(pyproject());
        let found = find_unused(Language::Python, &manifest, dir.path(), &[]).expect("unused");
        let names: Vec<&str> = found.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["attrs"]);
    }

    fn pyproject() -> &'static str {
        Ecosystem::Uv.manifest_name()
    }

    #[test]
    fn unused_crate_is_reported_with_its_line() {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        write_file(
            dir.path(),
            cargo_toml(),
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nregex = \"1\"\ncodegen = \"1\"\n",
        );
        write_file(dir.path(), "src/lib.rs", "use serde::Serialize;\n");
        write_file(dir.path(), "build.rs", "fn main() { codegen::run(); }\n");
        let manifest = dir.path().join(cargo_toml());
        let found = find_unused(Language::Rust, &manifest, dir.path(), &[]).expect("find unused");
        assert_eq!(
            found,
            vec![UnusedDep {
                line: 6,
                name: "regex".into()
            }]
        );
        let remaining = find_unused(Language::Rust, &manifest, dir.path(), &["regex".into()])
            .expect("find unused");
        assert_eq!(remaining, Vec::<UnusedDep>::new());
    }
}
