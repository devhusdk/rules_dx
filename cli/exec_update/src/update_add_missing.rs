use super::update_outdated::opam_snapshot_dir;
use super::update_unused::{self, Missing, Via};
use alloc::collections::BTreeMap;
use core::slice;
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, ResolvedTarget};
use dx_error::DxError;
use dx_exec_audit::origin_of_addition;
use dx_plan::resolve::QueryRunner;
use dx_update::discover::{
    Fetch, Origin, bcr, cabal, cargo, composer, cpan, go, hex, julia, maven, npm, nuget, opam,
    pub_dev, pypi, ruby, swiftpm,
};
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

#[derive(Clone, Copy)]
pub(super) struct Registries<'input> {
    pub fetch: &'input dyn Fetch,
    pub startup: &'input [String],
    pub workspace: &'input Path,
}

impl Registries<'_> {
    fn latest(&self, ecosystem: Ecosystem, name: &str) -> Result<String, DxError> {
        let fetch = self.fetch;
        match ecosystem {
            Ecosystem::Bazel => bcr::latest_stable(name, bcr::DEFAULT_BASE, fetch),
            Ecosystem::Cabal => cabal::latest_stable(name, cabal::DEFAULT_BASE, fetch),
            Ecosystem::Cargo => cargo::latest_stable(name, cargo::DEFAULT_BASE, fetch),
            Ecosystem::Composer => composer::latest_stable(name, composer::DEFAULT_BASE, fetch),
            Ecosystem::Cpan => cpan::latest_stable(name, cpan::DEFAULT_BASE, fetch),
            Ecosystem::Go => go::latest_stable(name, go::DEFAULT_BASE, fetch),
            Ecosystem::Hex => hex::latest_stable(name, hex::DEFAULT_BASE, fetch),
            Ecosystem::Julia => julia::latest_stable(name, julia::DEFAULT_BASE, fetch),
            Ecosystem::Maven => maven::latest_stable(name, maven::DEFAULT_BASE, fetch),
            Ecosystem::Npm => npm::latest_stable(name, npm::DEFAULT_BASE, fetch),
            Ecosystem::Nuget => nuget::latest_stable(name, nuget::DEFAULT_BASE, fetch),
            Ecosystem::Opam => {
                opam::latest_stable(name, &opam_snapshot_dir(self.workspace, self.startup)?)
            }
            Ecosystem::Pub => pub_dev::latest_stable(name, pub_dev::DEFAULT_BASE, fetch),
            Ecosystem::Ruby => ruby::latest_stable(name, ruby::DEFAULT_BASE, fetch),
            Ecosystem::SwiftPm => swiftpm::latest_stable(name, swiftpm::DEFAULT_BASE, fetch),
            Ecosystem::Uv => pypi::latest_stable(name, pypi::DEFAULT_BASE, fetch),
            Ecosystem::Ansible
            | Ecosystem::Bicep
            | Ecosystem::Dub
            | Ecosystem::Fpm
            | Ecosystem::LuaRocks
            | Ecosystem::PowerShell
            | Ecosystem::Zig => Err(DxError::failure(format!(
                "dx cannot look up the latest version of {name}: give one after the package name"
            ))),
        }
    }

    pub(super) fn newest(&self, set: &ResolvedSet, name: &str) -> Result<String, DxError> {
        self.refuse_withheld(set, name)?;
        self.latest(set.ecosystem, name)
    }

    fn refuse_withheld(&self, set: &ResolvedSet, name: &str) -> Result<(), DxError> {
        match origin_of_addition(self.workspace, set, name)
            .map_err(|error| DxError::from(&error))?
        {
            Origin::Public => Ok(()),
            Origin::Withheld(reason) => Err(DxError::failure(reason)),
        }
    }

    pub(super) fn uuid(&self, set: Option<&ResolvedSet>, name: &str) -> Result<String, DxError> {
        if let Some(found) = set {
            self.refuse_withheld(found, name)?;
        }
        julia::uuid(name, julia::DEFAULT_BASE, self.fetch)
    }
}

pub(super) fn manifest_for<'input>(
    manifests: &'input [String],
    file: &str,
) -> Option<&'input String> {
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
    registries: Registries<'_>,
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
        let text = fs::read_to_string(registries.workspace.join(&manifest))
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
        Err(error) => return Err(DxError::failure(error.to_string())),
        Ok(_) => {}
    }
    let version = registries.newest(set, &item.name)?;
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
    let registries = Registries {
        fetch,
        startup,
        workspace,
    };
    declare(resolved, items, registries)
}

fn declare(
    resolved: &[ResolvedTarget],
    items: Vec<Missing>,
    registries: Registries<'_>,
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
        match plan(target, &item, kind, &mut texts, registries) {
            Ok(Some(done)) => added.push(done),
            Ok(None) => {}
            Err(reason) => failures.push(format!("{}:{} ({reason})", item.set, item.name)),
        }
    }
    let mut pending = Vec::new();
    for manifest in added.iter().map(|done| &done.manifest) {
        if let Some(text) = texts.get(manifest) {
            pending.push((
                registries.workspace.join(manifest),
                text.as_bytes(),
                manifest,
            ));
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
    use crate::test_env::NoQuery;
    use core::cell::RefCell;
    use dx_adopt::dependency_sets::{DependencySet, RepoHub, Selection};
    use dx_test_scratch::write_file;

    fn target(set: &str, ecosystem: Ecosystem, manifest: &str, lock: &str) -> ResolvedTarget {
        ResolvedTarget {
            set: ResolvedSet::of(&DependencySet {
                name: set.to_owned(),
                ecosystem,
                manifests: vec![manifest.to_owned()],
                locks: vec![lock.to_owned()],
                repository: None,
                unread: None,
                hub: RepoHub::default(),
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
        let added = add_missing(root, &resolved, &registry, &NoQuery, &[]).expect("added");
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
            update_unused::find_missing(root, &resolved, &NoQuery, &[])
                .expect("hubs")
                .is_empty(),
            "{:?}",
            update_unused::find_missing(root, &resolved, &NoQuery, &[]).expect("hubs")
        );
        assert!(
            add_missing(root, &resolved, &registry, &NoQuery, &[])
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
        let resolved = [target("crates", Ecosystem::Cargo, manifest, lock)];
        let fetch = |url: &str| -> Result<String, DxError> { panic!("looked up {url}") };
        let error = add_missing(root, &resolved, &fetch, &NoQuery, &[]).expect_err("private");
        assert!(
            error
                .message()
                .contains("the private registry https://own.example.com"),
            "{error}"
        );
    }

    #[test]
    fn a_new_package_is_looked_up_only_when_the_project_gets_it_from_the_public_registry() {
        const CARGO: &str = "[package]\nname = \"x\"\n\n[dependencies]\n";
        const NPM: &str = "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n";
        const UV: &str =
            "[project]\nname = \"x\"\nversion = \"0.1.0\"\ndependencies = [\n  \"idna==3.0\",\n]\n";
        let own_uv = |settings: &str| format!("{UV}\n{settings}\n");
        let gems = |source: &str| format!("{source}\ngem \"rack\", \"3.0.0\"\n");
        let npm = |name: &'static str, rel: &'static str, text: &'static str, looked: bool| {
            (Ecosystem::Npm, name, NPM.to_owned(), rel, text, looked)
        };
        let cargo = |rel: &'static str, text: &'static str, looked: bool| {
            (Ecosystem::Cargo, "own", CARGO.to_owned(), rel, text, looked)
        };
        let other =
            |ecosystem: Ecosystem,
             name: &'static str,
             rel: &'static str,
             text: &'static str,
             looked: bool| { (ecosystem, name, String::new(), rel, text, looked) };
        let pub_lock = "app/pubspec.lock";
        let ruby = |source: &str, rel: &'static str, text: &'static str, looked: bool| {
            (Ecosystem::Ruby, "own", gems(source), rel, text, looked)
        };
        let uv = |manifest: String, rel: &'static str, text: &'static str, looked: bool| {
            (Ecosystem::Uv, "own", manifest, rel, text, looked)
        };
        for (ecosystem, name, text, rel, config, looked) in [
            npm("@own/new", "app/.npmrc", "", true),
            other(Ecosystem::Bazel, "own", "app/none", "", true),
            other(Ecosystem::Cabal, "own", "app/none", "", true),
            other(Ecosystem::Cpan, "Own", "app/none", "", true),
            (
                Ecosystem::Go,
                "example.com/own",
                "module example.com/app\n".to_owned(),
                "app/none",
                "",
                true,
            ),
            other(Ecosystem::Julia, "Own", "app/none", "", true),
            other(
                Ecosystem::Pub,
                "own",
                pub_lock,
                "packages:\n  path:\n    dependency: \"direct main\"\n    description: {name: path, url: \"https://pub.dev\"}\n    source: hosted\n    version: \"1.8.0\"\n",
                true,
            ),
            other(
                Ecosystem::Pub,
                "own",
                pub_lock,
                "packages:\n  path:\n    dependency: \"direct main\"\n    description: {name: path, url: \"https://own.example.com\"}\n    source: hosted\n    version: \"1.8.0\"\n",
                false,
            ),
            npm(
                "@own/new",
                "app/.npmrc",
                "@own:registry=https://own.example.com/\n",
                false,
            ),
            npm(
                "new",
                "app/.npmrc",
                "@own:registry=https://own.example.com/\n",
                true,
            ),
            npm(
                "new",
                "app/.npmrc",
                "registry=https://own.example.com/\n",
                false,
            ),
            npm(
                "@own/new",
                "app/pnpm-workspace.yaml",
                "registries:\n  '@own': https://own.example.com/\n",
                false,
            ),
            npm(
                "new",
                "app/.npmrc",
                "registry=https://mirror.example.com/npm\n",
                true,
            ),
            cargo("app/.cargo/config.toml", "[build]\njobs = 1\n", true),
            cargo(
                "app/.cargo/config.toml",
                "[registries.own]\nindex = \"sparse+https://own.example.com/\"\n",
                true,
            ),
            cargo(
                ".cargo/config.toml",
                "[registry]\ndefault = \"own\"\n[registries.own]\nindex = \"sparse+https://own.example.com/\"\n",
                false,
            ),
            cargo(
                "app/.cargo/config",
                "[registry]\ndefault = \"own\"\n",
                false,
            ),
            cargo(
                "app/.cargo/config.toml",
                "[registry]\ndefault = \"crates-io\"\n",
                true,
            ),
            cargo(
                "app/.cargo/config.toml",
                "[source.crates-io]\nreplace-with = \"own\"\n[source.own]\nregistry = \"sparse+https://own.example.com/\"\n",
                false,
            ),
            cargo(
                "app/.cargo/config.toml",
                "[source.crates-io]\nreplace-with = \"own\"\n[source.own]\nregistry = \"sparse+https://mirror.example.com/\"\n",
                true,
            ),
            cargo(
                "app/.cargo/config.toml",
                "[source.crates-io]\nreplace-with = \"vendor\"\n[source.vendor]\ndirectory = \"vendor\"\n",
                false,
            ),
            cargo("app/.cargo/config.toml", "[registry\n", false),
            ruby(
                "source \"https://rubygems.org\"",
                "app/.bundle/config",
                "",
                true,
            ),
            ruby(
                "source \"https://own.example.com\"",
                "app/.bundle/config",
                "",
                false,
            ),
            ruby(
                "source \"https://rubygems.org\"\nsource \"https://own.example.com\"",
                "app/.bundle/config",
                "",
                false,
            ),
            ruby("source ENV[\"OWN\"]", "app/.bundle/config", "", false),
            ruby(
                "source \"https://rubygems.org\"\nsource \"https://own.example.com\" do\n  gem \"b\"\nend",
                "app/.bundle/config",
                "",
                true,
            ),
            ruby(
                "source \"https://rubygems.org\"",
                "app/.bundle/config",
                "---\nBUNDLE_MIRROR__HTTPS://RUBYGEMS__ORG/: \"https://own.example.com\"\n",
                false,
            ),
            uv(UV.to_owned(), "app/README.md", "", true),
            uv(
                own_uv("[[tool.uv.index]]\nurl = \"https://own.example.com/simple\""),
                "app/README.md",
                "",
                false,
            ),
            uv(
                own_uv("[tool.uv]\nextra-index-url = [\"https://own.example.com/simple\"]"),
                "app/README.md",
                "",
                false,
            ),
            uv(
                UV.to_owned(),
                "uv.toml",
                "index-url = \"https://own.example.com/simple\"\n",
                false,
            ),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            let manifest = format!("app/{}", ecosystem.manifest_name());
            write_file(root, &manifest, &text);
            write_file(root, rel, config);
            write_file(root, "MODULE.bazel", "module(name = \"app\")\n");
            write_file(
                root,
                "security.toml",
                "registry_mirrors = [\"https://mirror.example.com\"]\n",
            );
            let lock = ecosystem.lockfiles().first().map_or_else(
                || "app/none.lock".to_owned(),
                |file| format!("app/{}", file.as_str()),
            );
            let set = target("deps", ecosystem, &manifest, &lock).set;
            let urls = RefCell::new(Vec::new());
            let fetch = |url: &str| -> Result<String, DxError> {
                urls.borrow_mut().push(url.to_owned());
                Err(DxError::failure("HTTP 404"))
            };
            let registries = Registries {
                fetch: &fetch,
                startup: &[],
                workspace: root,
            };
            let error = registries.newest(&set, name).expect_err("no version");
            let case = format!("{ecosystem:?} {name} {text}{config}: {error}");
            assert_eq!(urls.borrow().len(), usize::from(looked), "{case}");
            assert_eq!(error.message().contains("HTTP 404"), looked, "{case}");
        }
    }

    #[test]
    fn every_language_finds_the_latest_stable_version() {
        for (ecosystem, name, path, body, version) in [
            (
                Ecosystem::Cabal,
                "text",
                "hackage.haskell.org/package/text/preferred.json",
                r#"{"normal-version":["2.0","2.1.2"]}"#,
                "2.1.2",
            ),
            (
                Ecosystem::Composer,
                "psr/log",
                "repo.packagist.org/p2/psr/log.json",
                r#"{"packages":{"psr/log":[{"version":"4.0.0-beta1"},{"version":"3.0.2"}]}}"#,
                "3.0.2",
            ),
            (
                Ecosystem::Cpan,
                "Try::Tiny",
                "fastapi.metacpan.org/v1/module/Try::Tiny?fields=version,date,maturity",
                r#"{"version":"0.32","maturity":"released"}"#,
                "0.32",
            ),
            (
                Ecosystem::Hex,
                "jason",
                "hex.pm/api/packages/jason",
                r#"{"latest_stable_version":"1.4.4","releases":[]}"#,
                "1.4.4",
            ),
            (
                Ecosystem::Julia,
                "json",
                "raw.githubusercontent.com/JuliaRegistries/General/master/J/json/Versions.toml",
                "[\"0.21.4\"]\n[\"0.22.0\"]\nyanked = true\n",
                "0.21.4",
            ),
            (
                Ecosystem::Maven,
                "org.slf4j:slf4j-api",
                "repo1.maven.org/maven2/org/slf4j/slf4j-api/maven-metadata.xml",
                "<versions><version>2.0.16</version><version>2.1.0-alpha1</version></versions>",
                "2.0.16",
            ),
            (
                Ecosystem::Nuget,
                "NUnit",
                "api.nuget.org/v3-flatcontainer/nunit/index.json",
                r#"{"versions":["4.2.2","4.3.0-beta"]}"#,
                "4.2.2",
            ),
            (
                Ecosystem::Pub,
                "path",
                "pub.dev/api/packages/path",
                r#"{"latest":{"version":"1.9.1"}}"#,
                "1.9.1",
            ),
            (
                Ecosystem::SwiftPm,
                "github.com/apple/swift-log",
                "api.github.com/repos/apple/swift-log/tags?per_page=100",
                r#"[{"name":"1.6.1"},{"name":"v1.7.0-rc.1"}]"#,
                "1.6.1",
            ),
        ] {
            let fetch = |url: &str| {
                assert_eq!(url, format!("https://{path}"), "{ecosystem:?}");
                Ok(body.to_owned())
            };
            let registries = Registries {
                fetch: &fetch,
                startup: &[],
                workspace: Path::new(""),
            };
            assert_eq!(
                registries.latest(ecosystem, name).expect(name),
                version,
                "{ecosystem:?}"
            );
        }
    }

    #[test]
    fn a_julia_package_is_found_by_its_uuid() {
        let fetch = |url: &str| {
            assert!(url.ends_with("/J/JSON/Package.toml"), "{url}");
            Ok("name = \"JSON\"\nuuid = \"682c06a0\"\n".to_owned())
        };
        let registries = Registries {
            fetch: &fetch,
            startup: &[],
            workspace: Path::new(""),
        };
        assert_eq!(registries.uuid(None, "JSON").expect("uuid"), "682c06a0");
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
        let error = add_missing(root, &resolved, &registry, &NoQuery, &[]).expect_err("zzz fails");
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
