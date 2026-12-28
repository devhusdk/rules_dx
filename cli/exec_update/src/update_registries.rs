use super::update_outdated::opam_snapshot_dir;
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet};
use dx_error::DxError;
use dx_exec_audit::origin_of_addition;
use dx_update::discover::{
    Fetch, Origin, bcr, cabal, cargo, composer, cpan, go, hex, julia, maven, npm, nuget, opam,
    pub_dev, pypi, ruby, swiftpm,
};
use std::path::Path;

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
            | Ecosystem::Apt
            | Ecosystem::Bicep
            | Ecosystem::Terraform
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
        self.latest(set.ecosystem, name).map_err(|error| {
            if error.message() == "HTTP 404" {
                DxError::failure(format!(
                    "the {} registry has no package `{name}`: check the spelling",
                    set.ecosystem.name()
                ))
            } else {
                error
            }
        })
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
            let dir = dx_ecosystems::set_folder(manifest);
            dir.is_empty() || file == dir || file.starts_with(&format!("{dir}/"))
        })
        .max_by_key(|manifest| manifest.len())
        .or_else(|| manifests.first())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use dx_adopt::dependency_sets::{DependencySet, RepoHub, ResolvedTarget, Selection};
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
            assert_eq!(error.message().contains("has no package"), looked, "{case}");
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
}
