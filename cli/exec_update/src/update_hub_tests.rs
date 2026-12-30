use crate::test_env::{GraphRules, NoBazel, all_sets};
use crate::update_graph::Graph;
use crate::update_prune::prune;
use crate::update_unused::{emit_missing_text, emit_text, find, find_missing};
use core::iter;
use dx_adopt::dependency_sets::ResolvedTarget;
use dx_ecosystems::Ecosystem;
use dx_plan::resolve::QueryRunner;
use dx_test_scratch::{read_file, write_file};
use std::fs;
use std::path::Path;

const HUB_LOCK: &str = r#"{"packages": [{"name": "used", "version": "1"}, {"name": "idle", "version": "1"}, {"name": "extra", "version": "1"}]}"#;

const CARGO_LOCK: &str = "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.0.0\"\ndependencies = [\"idle\", \"used\"]\n\n[[package]]\nname = \"used\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"idle\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"extra\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";

const PNPM_LOCK: &str = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      used: {specifier: 1.0.0, version: 1.0.0}\n      idle: {specifier: 1.0.0, version: 1.0.0}\npackages:\n  used@1.0.0: {}\n  idle@1.0.0: {}\n  extra@1.0.0: {}\nsnapshots:\n  used@1.0.0: {}\n  idle@1.0.0: {}\n  extra@1.0.0: {}\n";

const PUB_LOCK: &str = "packages:\n  used: {dependency: direct main, description: {name: used, url: 'https://pub.dev'}, source: hosted, version: 1.0.0}\n  idle: {dependency: direct main, description: {name: idle, url: 'https://pub.dev'}, source: hosted, version: 1.0.0}\n  extra: {dependency: transitive, description: {name: extra, url: 'https://pub.dev'}, source: hosted, version: 1.0.0}\n";

const UV_LOCK: &str = "version = 1\n\n[[package]]\nname = \"used\"\nversion = \"1\"\nsource = { registry = \"https://pypi.org/simple\" }\n\n[[package]]\nname = \"idle\"\nversion = \"1\"\nsource = { registry = \"https://pypi.org/simple\" }\n\n[[package]]\nname = \"extra\"\nversion = \"1\"\nsource = { registry = \"https://pypi.org/simple\" }\n";

struct Row {
    beside: Option<(&'static str, &'static str)>,
    ecosystem: Ecosystem,
    extra: [&'static str; 2],
    idle: [&'static str; 2],
    lock: (&'static str, &'static str),
    manifest: (&'static str, &'static str),
    module: &'static str,
    set: &'static str,
    unknown: Option<&'static str>,
    used: &'static str,
}

const NAMED: Row = Row {
    beside: None,
    ecosystem: Ecosystem::Ansible,
    extra: ["extra", "@deps//extra"],
    idle: ["idle", "@deps//idle"],
    lock: ("app/deps.lock.json", HUB_LOCK),
    manifest: ("", ""),
    module: "",
    set: "deps",
    unknown: Some("@deps//:strange"),
    used: "@deps//used",
};

const ROWS: &[Row] = &[
    Row {
        extra: ["acme.extra", "@deps//acme.extra"],
        idle: ["acme.idle", "@deps//acme.idle"],
        lock: (
            "app/deps.lock.json",
            r#"{"packages": [{"name": "acme.used", "version": "1"}, {"name": "acme.idle", "version": "1"}, {"name": "acme.extra", "version": "1"}]}"#,
        ),
        manifest: (
            "app/requirements.yml",
            "---\ncollections:\n  - name: acme.used\n    version: 1.0.0\n  - name: acme.idle\n    version: 1.0.0\n",
        ),
        module: r#"ext = use_extension("@rules_dx//ansible:extensions.bzl", "ansible")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        used: "@deps//acme.used",
        ..NAMED
    },
    Row {
        beside: Some(("app/cabal.project", "packages: .\n")),
        ecosystem: Ecosystem::Cabal,
        extra: ["extra", "@deps//:extra"],
        idle: ["idle", "@deps//:idle"],
        lock: (
            "app/deps.lock.json",
            r#"{"packages": [{"name": "used", "extra": {"cabal_components": ["exe:tool"]}}, {"name": "idle", "extra": {"cabal_components": ["lib"]}}, {"name": "extra", "extra": {"cabal_components": ["lib"]}}]}"#,
        ),
        manifest: (
            "app/app.cabal",
            "cabal-version: 3.0\nname: app\nversion: 1\nlibrary\n  build-depends:\n    base,\n    used,\n    idle\n",
        ),
        module: r#"ext = use_extension("@rules_dx//haskell:extensions.bzl", "cabal")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        used: "@deps//:used-exe-tool",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Cargo,
        extra: ["extra", "@deps//extra-1.0.0"],
        idle: ["idle", "@deps//idle"],
        lock: ("app/Cargo.lock", CARGO_LOCK),
        manifest: (
            "app/Cargo.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\nrenamed = { package = \"used\", version = \"1\" }\nidle = \"1\"\n",
        ),
        module: r#"ext = use_extension("@rules_dx//rust:extensions.bzl", "cargo")
ext.from_cargo(name = "deps", cargo_lock = "//app:Cargo.lock", cargo_toml = "//app:Cargo.toml")"#,
        used: "@deps//used-1.0.0",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Composer,
        extra: ["acme/extra", "@deps//acme/extra"],
        idle: ["acme/idle", "@deps//acme/idle"],
        lock: (
            "app/deps.lock.json",
            r#"{"packages": [{"name": "acme/used", "version": "1"}, {"name": "acme/idle", "version": "1"}, {"name": "acme/extra", "version": "1"}]}"#,
        ),
        manifest: (
            "app/composer.json",
            "{\n  \"require\": {\n    \"acme/used\": \"1\",\n    \"acme/idle\": \"1\"\n  }\n}\n",
        ),
        module: r#"ext = use_extension("@rules_dx//php:extensions.bzl", "composer")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        used: "@deps//acme/used",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Cpan,
        extra: ["Acme-Extra", "@deps//Acme-Extra"],
        idle: ["Acme::Idle", "@deps//Acme-Idle"],
        lock: (
            "app/deps.lock.json",
            r#"{"packages": [{"name": "Acme-Used", "version": "1", "provides": ["Acme::Used"]}, {"name": "Acme-Idle", "version": "1", "provides": ["Acme::Idle"]}, {"name": "Acme-Extra", "version": "1", "provides": ["Acme::Extra"]}]}"#,
        ),
        manifest: (
            "app/cpanfile",
            "requires 'Acme::Used', '1';\nrequires 'Acme::Idle', '1';\n",
        ),
        module: r#"ext = use_extension("@rules_dx//perl:extensions.bzl", "cpan")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        used: "@deps//Acme-Used",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Dub,
        manifest: (
            "app/dub.json",
            "{\n  \"name\": \"app\",\n  \"dependencies\": {\n    \"used\": \"1.0.0\",\n    \"idle\": \"1.0.0\"\n  }\n}\n",
        ),
        module: r#"ext = use_extension("@rules_dx//d:extensions.bzl", "dub")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Fpm,
        manifest: (
            "app/fpm.toml",
            "name = \"app\"\n\n[dependencies]\nused = \"1\"\nidle = \"1\"\n",
        ),
        module: r#"ext = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        ..NAMED
    },
    Row {
        beside: None,
        ecosystem: Ecosystem::Go,
        idle: ["example.com/idle", "@com_example_idle"],
        lock: ("app/go.mod", ""),
        manifest: (
            "app/go.mod",
            "module example.com/app\n\ngo 1.25\n\nrequire (\n\texample.com/used v1.0.0\n\texample.com/idle v1.0.0\n)\n",
        ),
        extra: ["", ""],
        module: r#"ext = use_extension("@rules_dx//go:extensions.bzl", "go_deps")
ext.from_file(go_mod = "//app:go.mod")"#,
        set: "go",
        unknown: Some("@com_example_strange//:strange"),
        used: "@com_example_used//pkg/inner:inner",
    },
    Row {
        ecosystem: Ecosystem::Hex,
        manifest: (
            "app/mix.exs",
            "defmodule App.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :app, version: \"0.1.0\", deps: deps()]\n  end\n\n  defp deps do\n    [\n      {:used, \"~> 1.0\"},\n      {:idle, \"~> 1.0\"}\n    ]\n  end\nend\n",
        ),
        module: r#"ext = use_extension("@rules_dx//elixir:extensions.bzl", "hex")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Julia,
        extra: ["Extra", "@deps//:Extra"],
        idle: ["Idle", "@deps//:Idle"],
        lock: (
            "app/Manifest.bazel.json",
            r#"{"Used": {}, "Idle": {}, "Extra": {}}"#,
        ),
        manifest: (
            "app/Project.toml",
            "name = \"App\"\n\n[deps]\nUsed = \"682c06a0-de6a-54ab-a142-c8b1cf79cde6\"\nIdle = \"336ed68f-0bac-5ca0-87d4-7b16caf5d00b\"\n",
        ),
        module: r#"ext = use_extension("@rules_dx//julia:extensions.bzl", "julia_pkg")
ext.from_manifest(name = "deps", lockfile = "//app:Manifest.bazel.json")"#,
        used: "@deps//:Used",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::LuaRocks,
        manifest: (
            "app/app-1.0-1.rockspec",
            "package = \"app\"\nversion = \"1.0-1\"\ndependencies = {\n  \"lua >= 5.1\",\n  \"used >= 1\",\n  \"idle >= 1\",\n}\n",
        ),
        module: r#"ext = use_extension("@rules_dx//lua:extensions.bzl", "luarocks")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Maven,
        extra: ["acme:extra", "@deps//:acme_extra"],
        idle: ["acme:idle", "@deps//:acme_idle"],
        lock: (
            "app/maven_install.json",
            r#"{"artifacts": {"acme:used": {"version": "1"}, "acme:idle": {"version": "1"}, "acme:extra": {"version": "1"}}}"#,
        ),
        manifest: (
            "app/gradle/libs.versions.toml",
            "[libraries]\nused = { module = \"acme:used\", version = \"1\" }\nidle = { module = \"acme:idle\", version = \"1\" }\n",
        ),
        module: r#"ext = use_extension("@rules_dx//java:extensions.bzl", "maven")
ext.install(name = "deps", lock_file = "//app:maven_install.json")
ext.from_toml(name = "deps", libs_versions_toml = "//app:gradle/libs.versions.toml")"#,
        used: "@deps//:acme_used",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Npm,
        extra: ["extra", "//app:node_modules/extra"],
        idle: ["idle", "//app:node_modules/idle"],
        lock: ("app/pnpm-lock.yaml", PNPM_LOCK),
        manifest: (
            "app/package.json",
            "{\n  \"dependencies\": {\n    \"used\": \"1.0.0\",\n    \"idle\": \"1.0.0\"\n  }\n}\n",
        ),
        module: r#"ext = use_extension("@rules_dx//javascript:extensions.bzl", "npm")
ext.npm_translate_lock(name = "deps", pnpm_lock = "//app:pnpm-lock.yaml")"#,
        unknown: None,
        used: "//app:node_modules/used",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Nuget,
        extra: ["Acme.Extra", "@deps//acme.extra"],
        idle: ["Acme.Idle", "@deps//acme.idle"],
        lock: (
            "app/deps.lock.json",
            r#"{"packages": [{"name": "Acme.Used", "version": "1"}, {"name": "Acme.Idle", "version": "1"}, {"name": "Acme.Extra", "version": "1"}]}"#,
        ),
        manifest: (
            "app/Directory.Packages.props",
            "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"Acme.Used\" Version=\"1\" />\n    <PackageVersion Include=\"Acme.Idle\" Version=\"1\" />\n  </ItemGroup>\n</Project>\n",
        ),
        module: r#"ext = use_extension("@rules_dx//csharp:extensions.bzl", "nuget")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        used: "@deps//acme.used",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Opam,
        manifest: (
            "app/app.opam",
            "opam-version: \"2.0\"\ndepends: [\n  \"used\" {>= \"1\"}\n  \"idle\" {>= \"1\"}\n]\n",
        ),
        module: r#"ext = use_extension("@rules_dx//ocaml:extensions.bzl", "opam")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::PowerShell,
        manifest: (
            "app/PSGallery.requirements.psd1",
            "@{\n    used = '1.0.0'\n    idle = '1.0.0'\n}\n",
        ),
        module: r#"ext = use_extension("@rules_dx//powershell:extensions.bzl", "powershell")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Pub,
        extra: ["extra", "@deps//:extra"],
        idle: ["idle", "@deps//:idle"],
        lock: ("app/pubspec.lock", PUB_LOCK),
        manifest: (
            "app/pubspec.yaml",
            "name: app\ndependencies:\n  used: ^1.0.0\n  idle: ^1.0.0\n",
        ),
        module: r#"ext = use_extension("@rules_dx//dart:extensions.bzl", "pub")
ext.from_lock(name = "deps", lock = "//app:pubspec.lock")"#,
        used: "@deps//:used",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Ruby,
        manifest: (
            "app/Gemfile",
            "source \"https://rubygems.org\"\n\ngem \"used\", \"1\"\ngem \"idle\", \"1\"\n",
        ),
        module: r#"ext = use_extension("@rules_dx//ruby:extensions.bzl", "ruby")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        used: "@deps//bin:used",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::SwiftPm,
        manifest: (
            "app/Package.swift",
            "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(\n    name: \"App\",\n    dependencies: [\n        .package(url: \"https://example.com/acme/used.git\", from: \"1.0.0\"),\n        .package(url: \"https://example.com/acme/idle.git\", from: \"1.0.0\"),\n    ]\n)\n",
        ),
        module: r#"ext = use_extension("@rules_dx//swift:extensions.bzl", "swiftpm")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Uv,
        lock: ("app/uv.lock", UV_LOCK),
        manifest: (
            "app/pyproject.toml",
            "[project]\nname = \"app\"\nversion = \"1\"\ndependencies = [\n  \"used>=1\",\n  \"idle>=1\",\n]\n",
        ),
        module: r#"ext = use_extension("@rules_dx//python:extensions.bzl", "uv")
ext.project(hub_name = "deps", lock = "//app:uv.lock", pyproject = "//app:pyproject.toml")"#,
        set: "deps-app",
        ..NAMED
    },
    Row {
        ecosystem: Ecosystem::Zig,
        manifest: (
            "app/build.zig.zon",
            ".{\n    .name = .app,\n    .version = \"0.1.0\",\n    .dependencies = .{\n        .used = .{\n            .url = \"https://example.com/used.tar.gz\",\n            .hash = \"1220aaaa\",\n        },\n        .idle = .{\n            .url = \"https://example.com/idle.tar.gz\",\n            .hash = \"1220bbbb\",\n        },\n    },\n    .paths = .{\"\"},\n}\n",
        ),
        module: r#"ext = use_extension("@rules_dx//zig:extensions.bzl", "zig")
ext.lock(name = "deps", lock = "//app:deps.lock.json")"#,
        ..NAMED
    },
];

fn report(root: &Path, sets: &[ResolvedTarget], query: &dyn QueryRunner) -> Result<String, String> {
    let graph = Graph::new(root, query, &[], sets);
    let mut text = Vec::new();
    let found = find(&graph, sets).map_err(|error| error.to_string())?;
    emit_text(&mut text, &found).expect("text");
    let missing = find_missing(&graph, sets).map_err(|error| error.to_string())?;
    emit_missing_text(&mut text, &missing).expect("text");
    Ok(String::from_utf8(text).expect("UTF-8"))
}

impl Row {
    fn is_linked(&self) -> bool {
        self.ecosystem == Ecosystem::Npm
    }

    fn repos(&self) -> String {
        if self.ecosystem == Ecosystem::Go {
            r#"use_repo(ext, "com_example_used", "com_example_idle", "com_example_strange")"#
        } else {
            r#"use_repo(ext, "deps")"#
        }
        .to_owned()
    }

    fn write(&self, root: &Path, more: &str) {
        write_file(root, self.lock.0, self.lock.1);
        for (path, text) in iter::once(self.manifest).chain(self.beside) {
            write_file(root, path, text);
        }
        write_file(root, "MODULE.bazel", &format!("{}\n{more}\n", self.module));
    }

    fn declared(&self) -> String {
        let line = self
            .manifest
            .1
            .lines()
            .position(|line| line.contains(self.idle[0].rsplit('/').next().expect("name")))
            .expect("the idle package is declared")
            + 1;
        format!(
            "{}: {} (declared in {}:{line})",
            self.set, self.idle[0], self.manifest.0
        )
    }

    fn unused(&self) -> String {
        let bundle = if self.ecosystem == Ecosystem::Maven {
            MAVEN_BUNDLE
        } else {
            ""
        };
        format!(
            "unused: {}: no target uses it; if needed, add {} to deps or data{bundle}\n",
            self.declared(),
            self.idle[1]
        )
    }

    fn report(&self, root: &Path, inputs: &[&str]) -> Result<String, String> {
        let links = [self.used, self.idle[1], self.extra[1]];
        let mut rules = vec![("//app:bin", inputs)];
        if self.is_linked() {
            rules.extend(links.iter().map(|&link| (link, &[][..])));
        }
        report(root, &all_sets(root), &GraphRules { rules: &rules })
    }
}

fn canonical(label: &str) -> String {
    label.replacen('@', "@@rules++ext+", 1)
}

#[test]
fn every_ecosystem_with_a_manifest_parser_has_a_row() {
    for ecosystem in Ecosystem::ALL {
        let is_listed = ROWS.iter().any(|row| row.ecosystem == ecosystem);
        let is_parsed = dx_depcheck::manifest_language(ecosystem).is_some();
        assert_eq!(is_listed, is_parsed, "{ecosystem:?}");
    }
}

#[test]
fn a_package_is_used_unused_missing_or_not_checked_by_what_the_graph_says() {
    for row in ROWS {
        let dir = dx_test_scratch::tempdir("dx-exec-update-hub-");
        let root = dir.path();
        let repos = row.repos();
        row.write(root, &repos);
        let context = format!("{:?}", row.ecosystem);
        let [_, idle] = row.idle;
        assert_eq!(row.report(root, &[row.used]), Ok(row.unused()), "{context}");
        assert_eq!(
            row.report(root, &[row.used, idle]),
            Ok(String::new()),
            "{context}: both used"
        );
        let [name, extra] = row.extra;
        if !name.is_empty() {
            assert_eq!(
                row.report(root, &[row.used, idle, extra]),
                Ok(format!(
                    "missing: {}: {name} (used by //app:bin); add it with `dx add` or to the manifest by hand\n",
                    row.set
                )),
                "{context}: undeclared"
            );
        }
        if !row.is_linked() {
            let labels = [row.used, idle, extra]
                .into_iter()
                .filter(|label| !label.is_empty())
                .map(canonical)
                .collect::<Vec<_>>();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            assert_eq!(
                row.report(root, &labels),
                Ok(String::new()),
                "{context}: names of another module"
            );
        }
        if let Some(unknown) = row.unknown {
            assert_eq!(
                row.report(root, &[row.used, unknown]),
                Ok(format!(
                    "not checked: {}: {unknown} matches no locked package\n",
                    row.declared()
                )),
                "{context}: a label dx does not know"
            );
        }
        row.write(root, &format!("{repos}\nregister_toolchains(\"{idle}\")"));
        assert_eq!(
            row.report(root, &[row.used]),
            Ok(format!(
                "not checked: {}: MODULE.bazel names it\n",
                row.declared()
            )),
            "{context}: named in the module file"
        );
        if !row.is_linked() {
            row.write(root, "");
            assert_eq!(
                row.report(root, &[row.used]),
                Ok(format!(
                    "not checked: {}: {}: its packages have no Bazel labels\n",
                    row.set, row.manifest.0
                )),
                "{context}: no repository"
            );
        }
    }
}

#[test]
fn prune_removes_the_unused_package_or_nothing() {
    let mut refused = Vec::new();
    for row in ROWS {
        let dir = dx_test_scratch::tempdir("dx-exec-update-hub-");
        let root = dir.path();
        row.write(root, &row.repos());
        let context = format!("{:?}", row.ecosystem);
        let links = [
            ("//app:bin", &[row.used][..]),
            (row.used, &[]),
            (row.idle[1], &[]),
        ];
        let graph = GraphRules { rules: &links };
        let sets = all_sets(root);
        let found = find(&Graph::new(root, &graph, &[], &sets), &sets).expect(&context);
        let pruned = prune(root, &found.unused).expect(&context);
        if pruned.removed.is_empty() {
            assert_eq!(read_file(root, row.manifest.0), row.manifest.1, "{context}");
            refused.push(row.ecosystem);
            continue;
        }
        assert_eq!(pruned.removed, found.unused, "{context}");
        let language = dx_depcheck::manifest_language(row.ecosystem).expect("a language");
        let left: Vec<String> = dx_depcheck::declared(language, &root.join(row.manifest.0))
            .expect(&context)
            .into_iter()
            .map(|dep| dep.name)
            .collect();
        assert!(!left.is_empty(), "{context}: the used package is gone");
        assert!(
            !left.iter().any(|name| name == row.idle[0]),
            "{context}: {left:?}"
        );
    }
    assert_eq!(refused, [Ecosystem::Ansible, Ecosystem::Zig]);
}

#[test]
fn what_dx_cannot_read_is_never_called_unused() {
    for row in ROWS {
        let dir = dx_test_scratch::tempdir("dx-exec-update-hub-");
        let root = dir.path();
        row.write(root, &row.repos());
        let sets = all_sets(root);
        let links = [(row.used, &[][..]), (row.idle[1], &[]), ("//app:bin", &[])];
        let graph = GraphRules { rules: &links };
        let context = format!("{:?}", row.ecosystem);
        let read = report(root, &sets, &graph).expect(&context);
        assert!(read.contains("unused: "), "{context}: {read}");
        let offline = Graph::new(root, &NoBazel, &[], &sets);
        for error in [
            find(&offline, &sets).expect_err(&context),
            find_missing(&offline, &sets).expect_err(&context),
        ] {
            assert!(
                error.message().starts_with("cannot read the build graph"),
                "{context}: {error}"
            );
        }
        let empty = report(root, &sets, &GraphRules { rules: &[] }).expect(&context);
        assert!(!empty.contains("unused: "), "{context}: {empty}");
        for file in [row.lock.0, row.manifest.0, "MODULE.bazel"] {
            row.write(root, &row.repos());
            for broken in ["<<<<<<< ours\n", "}{"] {
                write_file(root, file, broken);
                let text = report(root, &sets, &graph).unwrap_or_default();
                assert!(!text.contains("unused: "), "{context} {file}: {text}");
            }
        }
        for file in [row.lock.0, row.manifest.0] {
            row.write(root, &row.repos());
            fs::remove_file(root.join(file)).expect(file);
            let text = report(root, &sets, &graph).unwrap_or_default();
            assert!(!text.contains("unused: "), "{context} no {file}: {text}");
        }
    }
}

#[test]
fn a_set_dx_could_not_read_leaves_the_others_checked() {
    const BROKEN: &str = r#"other = use_extension("@rules_dx//rust:extensions.bzl", "cargo")
other.from_cargo(name = "broken", cargo_lock = "//rs:Cargo.lock", cargo_toml = "//rs:Cargo.toml")
use_repo(other, "broken")"#;
    for row in ROWS {
        let dir = dx_test_scratch::tempdir("dx-exec-update-hub-");
        let root = dir.path();
        row.write(root, &format!("{}\n{BROKEN}", row.repos()));
        write_file(root, "rs/Cargo.toml", "[package\n");
        write_file(root, "rs/Cargo.lock", CARGO_LOCK);
        let unread = all_sets(root)
            .iter()
            .filter(|target| target.set.unread.is_some())
            .count();
        assert_eq!(unread, 1, "{:?}", row.ecosystem);
        assert_eq!(
            row.report(root, &[row.used]),
            Ok(row.unused()),
            "{:?}",
            row.ecosystem
        );
    }
}

#[test]
fn a_shared_hub_beside_a_broken_manifest_is_an_error_not_a_missing_package() {
    const BESIDE: &str = r#"ext.project(hub_name = "deps", lock = "//rs:uv.lock", pyproject = "//rs:pyproject.toml")"#;
    let row = ROWS
        .iter()
        .find(|row| row.ecosystem == Ecosystem::Uv)
        .expect("a row");
    let dir = dx_test_scratch::tempdir("dx-exec-update-hub-");
    let root = dir.path();
    row.write(root, &format!("{}\n{BESIDE}", row.repos()));
    write_file(root, "rs/pyproject.toml", "[project\n");
    write_file(root, "rs/uv.lock", UV_LOCK);
    let [_, idle] = row.idle;
    let [_, extra] = row.extra;
    let error = row
        .report(root, &[row.used, idle, extra])
        .expect_err("a broken manifest");
    assert!(error.starts_with("read rs/pyproject.toml:"), "{error}");
}

struct Special {
    ecosystem: Ecosystem,
    files: &'static [(&'static str, &'static str)],
    name: &'static str,
    rules: &'static [(&'static str, &'static [&'static str])],
    want: &'static str,
}

const MAVEN_BUNDLE: &str =
    ", or, if no source imports it, add its alias to `runtime` or `testRuntime` under `[bundles]`";

const SPECIAL: &[Special] = &[
    Special {
        ecosystem: Ecosystem::Maven,
        files: &[(
            "app/maven_install.json",
            r#"{"artifacts": {"acme:used": {"version": "1"}, "acme:idle": {"version": "1"}, "acme:mid": {"version": "1"}, "acme:extra": {"version": "1"}, "org.junit.platform:junit-platform-launcher": {"version": "1"}}, "dependencies": {"acme:idle": ["acme:mid"], "acme:mid": ["acme:extra:jdk8"]}}"#,
        )],
        name: "a maven artifact used only through what it brings in",
        rules: &[("//app:bin", &["@deps//:acme_used", "@deps//:acme_extra"])],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Maven,
        files: &[(
            "app/maven_install.json",
            r#"{"artifacts": {"acme:used": {"version": "1"}, "acme:idle": {"version": "1"}, "acme:mid": {"version": "1"}, "acme:extra": {"version": "1"}, "org.junit.platform:junit-platform-launcher": {"version": "1"}}, "dependencies": {"acme:idle": ["acme:extra"], "acme:used": ["acme:extra"]}}"#,
        )],
        name: "a maven artifact another used one already brings in",
        rules: &[("//app:bin", &["@deps//:acme_used", "@deps//:acme_extra"])],
        want: "unused: deps: acme:idle (declared in app/gradle/libs.versions.toml:3): no target uses it; if needed, add @deps//:acme_idle to deps or data, or, if no source imports it, add its alias to `runtime` or `testRuntime` under `[bundles]`\nmissing: deps: acme:extra (used by //app:bin); add it with `dx add` or to the manifest by hand\n",
    },
    Special {
        ecosystem: Ecosystem::Maven,
        files: &[(
            "app/maven_install.json",
            r#"{"artifacts": {"acme:used": {"version": "1"}, "acme:idle": {"version": "1"}, "acme:mid": {"version": "1"}, "acme:extra": {"version": "1"}, "org.junit.platform:junit-platform-launcher": {"version": "1"}, "org.junit.jupiter:junit-jupiter-engine": {"version": "1"}}, "dependencies": {"acme:idle": ["org.junit.jupiter:junit-jupiter-engine"], "org.junit.jupiter:junit-jupiter-engine": ["acme:mid"]}}"#,
        )],
        name: "a maven artifact that brings in the engine dx would add",
        rules: &[(
            "//app:bin",
            &[
                "@deps//:acme_used",
                "@deps//:org_junit_jupiter_junit_jupiter_engine",
            ],
        )],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Maven,
        files: &[(
            "app/maven_install.json",
            r#"{"artifacts": {"acme:used": {"version": "1"}, "acme:idle": {"version": "1"}, "acme:mid": {"version": "1"}, "acme:extra": {"version": "1"}, "org.junit.platform:junit-platform-launcher": {"version": "1"}}, "dependencies": {}}"#,
        )],
        name: "the artifacts dx adds for tests are not missing",
        rules: &[(
            "//app:bin",
            &[
                "@deps//:acme_used",
                "@deps//:acme_idle",
                "@deps//:org_junit_platform_junit_platform_launcher",
            ],
        )],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Maven,
        files: &[
            (
                "app/maven_install.json",
                r#"{"artifacts": {"org.jetbrains.kotlin:kotlin-test": {"version": "1"}, "org.jetbrains.kotlin:kotlin-test-junit5": {"version": "1"}}, "dependencies": {"org.jetbrains.kotlin:kotlin-test-junit5": ["org.jetbrains.kotlin:kotlin-test"]}}"#,
            ),
            (
                "app/gradle/libs.versions.toml",
                "[libraries]\nkotlin-test = { module = \"org.jetbrains.kotlin:kotlin-test\", version = \"1\" }\n",
            ),
        ],
        name: "the kotlin-test that dx extends with a framework",
        rules: &[(
            "//app:bin",
            &["@deps//:org_jetbrains_kotlin_kotlin_test_junit5"],
        )],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Composer,
        files: &[
            (
                "app/composer.json",
                "{\n  \"require-dev\": {\n    \"phpunit/phpunit\": \"1\"\n  }\n}\n",
            ),
            (
                "app/deps.lock.json",
                r#"{"packages": [{"name": "phpunit/phpunit", "version": "1"}]}"#,
            ),
        ],
        name: "the PHPUnit that php_test brings itself",
        rules: &[("//app:bin", &[])],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[(
            ".github/workflows/ci.yml",
            "jobs:\n  a:\n    steps:\n      - run: bazel run @deps//idle -- --check\n",
        )],
        name: "a label only a CI workflow runs",
        rules: &[("//app:bin", &["@deps//used"])],
        want: "not checked: deps: idle (declared in app/Cargo.toml:6): .github/workflows/ci.yml names it\n",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[("tools/run.sh", "#!/bin/sh\nbazel run \"@deps//idle\"\n")],
        name: "a label only a script runs",
        rules: &[("//app:bin", &["@deps//used"])],
        want: "not checked: deps: idle (declared in app/Cargo.toml:6): tools/run.sh names it\n",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[
            (
                "app/Cargo.toml",
                "[package]\nname = \"app\"\n\n[dependencies]\nused = \"1\"\nidle = { version = \"1\", features = [\"vendored\"] }\n",
            ),
            (
                "app/Cargo.lock",
                "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.0.0\"\ndependencies = [\"idle\", \"used\"]\n\n[[package]]\nname = \"used\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\ndependencies = [\"idle\"]\n\n[[package]]\nname = \"idle\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
            ),
        ],
        name: "a crate declared to turn on a feature",
        rules: &[("//app:bin", &["@deps//used"])],
        want: "not checked: deps: idle (declared in app/Cargo.toml:6): it may only turn on features for a crate that depends on it\n",
    },
    Special {
        ecosystem: Ecosystem::Go,
        files: &[
            (
                "app/go.mod",
                "module example.com/app\n\ngo 1.25\n\nrequire (\n\texample.com/used v1.0.0\n\tgithub.com/bazelbuild/rules_go v0.60.0\n\tgithub.com/bazelbuild/bazel-gazelle v0.45.0\n\tgithub.com/bazelbuild/bazel-skylib v1.8.0\n)\n",
            ),
            (
                "MODULE.bazel",
                "bazel_dep(name = \"rules_go\", repo_name = \"io_bazel_rules_go\")\nbazel_dep(name = \"gazelle\")\nbazel_dep(name = \"bazel_skylib\")\next = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\")\next.from_file(go_mod = \"//app:go.mod\")\nuse_repo(ext, \"com_example_used\")\n",
            ),
        ],
        name: "a module that a bazel_dep provides",
        rules: &[(
            "//app:bin",
            &[
                "@com_example_used//:used",
                "@io_bazel_rules_go//go/runfiles",
                "@gazelle//rule",
                "@@bazel_skylib+//lib:paths",
            ],
        )],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[],
        name: "all_crate_deps gives every crate by its version",
        rules: &[(
            "//app:bin",
            &["@deps//:idle-1.0.0", "@@rules_rs++crate+deps//:used-1.0.0"],
        )],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[],
        name: "a crate with a repository of its own",
        rules: &[(
            "//app:bin",
            &["@deps//used", "@@rules_rs++crate+deps__idle-1.0.0//:idle"],
        )],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[],
        name: "the binary of a crate",
        rules: &[(
            "//app:bin",
            &["@deps//used", "@@rules_rs++crate+deps//idle__cli:idle__cli"],
        )],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[],
        name: "a package of the same name in another repository",
        rules: &[("//app:bin", &["@deps//used", "@other//idle"])],
        want: "unused: deps: idle (declared in app/Cargo.toml:6): no target uses it; if needed, add @deps//idle to deps or data\n",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[(".bazelrc", "build --@rules_x//:plugin=@deps//idle\n")],
        name: "a flag in .bazelrc",
        rules: &[("//app:bin", &["@deps//used"])],
        want: "not checked: deps: idle (declared in app/Cargo.toml:6): .bazelrc names it\n",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[(
            "MODULE.bazel",
            r#"ext = use_extension("@rules_dx//rust:extensions.bzl", "cargo")
ext.from_cargo(name = "deps", cargo_lock = "//app:Cargo.lock", cargo_toml = "//app:Cargo.toml")
use_repo(ext, crates = "deps")
"#,
        )],
        name: "a hub under another name",
        rules: &[("//app:bin", &["@crates//used", "@deps//idle"])],
        want: "unused: deps: idle (declared in app/Cargo.toml:6): no target uses it; if needed, add @crates//idle to deps or data\n",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[(
            "app/Cargo.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\ngone = \"1\"\nlost = \"1\"\nused = \"1\"\n",
        )],
        name: "several crates the lock does not have",
        rules: &[("//app:bin", &["@deps//used"])],
        want: "not checked: deps: gone, lost (declared in app/Cargo.toml): they have no label in the hub\n",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[(
            "app/Cargo.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\ngone = \"1\"\nused = \"1\"\nidle = \"1\"\n",
        )],
        name: "a crate the lock does not have",
        rules: &[("//app:bin", &["@deps//used"])],
        want: "unused: deps: idle (declared in app/Cargo.toml:7): no target uses it; if needed, add @deps//idle to deps or data\nnot checked: deps: gone (declared in app/Cargo.toml:5): it has no label in the hub\n",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[
            (
                "app/Cargo.toml",
                "[workspace]\nmembers = [\"lib\"]\n\n[workspace.dependencies]\nidle = \"1\"\nshared = { path = \"shared\" }\n",
            ),
            (
                "app/lib/Cargo.toml",
                "[package]\nname = \"lib\"\n\n[dependencies]\nidle.workspace = true\nlocal = { path = \"../local\" }\nshared.workspace = true\nused = \"1\"\n",
            ),
        ],
        name: "crates of a workspace and crates on a path",
        rules: &[("//app/lib:lib", &["@deps//used"])],
        want: "unused: deps: idle (declared in app/lib/Cargo.toml:5): no target uses it; if needed, add @deps//idle to deps or data\n",
    },
    Special {
        ecosystem: Ecosystem::Cargo,
        files: &[
            (
                "app/Cargo.toml",
                "[workspace]\nmembers = [\"lib\"]\n\n[package]\nname = \"app\"\n\n[dependencies]\nidle = \"1\"\n",
            ),
            (
                "app/lib/Cargo.toml",
                "[package]\nname = \"lib\"\n\n[dependencies]\nused = \"1\"\n",
            ),
        ],
        name: "a crate another member declares",
        rules: &[
            ("//app:bin", &["@deps//idle", "@deps//used"]),
            ("//app/lib:lib", &[]),
        ],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Ansible,
        files: &[(
            "app/requirements.yml",
            "---\nroles:\n  - name: acme.role\n    version: 1.0.0\ncollections:\n  - name: acme.used\n    version: 1.0.0\n",
        )],
        name: "roles",
        rules: &[("//app:bin", &["@deps//acme.used"])],
        want: "not checked: deps: roles in app/requirements.yml: dx does not lock roles\n",
    },
    Special {
        ecosystem: Ecosystem::Composer,
        files: &[(
            "app/composer.json",
            "{\n  \"require\": {\n    \"acme/idle\": \"1\"\n  },\n  \"scripts\": {\"check\": \"idle\"}\n}\n",
        )],
        name: "a Composer script",
        rules: &[("//app:bin", &["@deps//acme/used"])],
        want: "not checked: deps: acme/idle (declared in app/composer.json:3): a script in app/composer.json may run it\nmissing: deps: acme/used (used by //app:bin); add it with `dx add` or to the manifest by hand\n",
    },
    Special {
        ecosystem: Ecosystem::Composer,
        files: &[(
            "app/composer.json",
            "{\n  \"require\": {\n    \"acme/idle\": \"1\"\n  },\n  \"config\": {\"allow-plugins\": {\"acme/idle\": true}}\n}\n",
        )],
        name: "a Composer plugin",
        rules: &[("//app:bin", &[])],
        want: "not checked: deps: acme/idle (declared in app/composer.json:3): a script in app/composer.json may run it\n",
    },
    Special {
        ecosystem: Ecosystem::Go,
        files: &[(
            "app/go.mod",
            "module example.com/app\n\ngo 1.25\n\ntool example.com/idle/cmd/gen\n\nrequire (\n\texample.com/idle v1.0.0\n\texample.com/used v1.0.0 // indirect\n)\n",
        )],
        name: "Go tools and indirect modules",
        rules: &[("//app:bin", &[])],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Nuget,
        files: &[],
        name: "NuGet packages in the letters of their own names",
        rules: &[(
            "//app:bin",
            &["@deps//Acme.Used", "@@rules_dx++nuget+deps//Acme.Idle"],
        )],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Npm,
        files: &[],
        name: "a tool config",
        rules: &[
            ("//app:bin", &["//app:node_modules/used"]),
            (
                "@@rules_dx++dx+dx_workspace//:eslint",
                &["//app:node_modules/idle"],
            ),
            ("//app:node_modules/idle", &[]),
            ("//app:node_modules/used", &[]),
        ],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Npm,
        files: &[
            (
                "app/package.json",
                "{\n  \"scripts\": {\"build\": \"idle --fast\"},\n  \"dependencies\": {\n    \"used\": \"1.0.0\",\n    \"idle\": \"1.0.0\"\n  }\n}\n",
            ),
            (
                "app/pnpm-lock.yaml",
                "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      used: {specifier: 1.0.0, version: 1.0.0}\n      idle: {specifier: 1.0.0, version: 1.0.0}\npackages:\n  used@1.0.0: {}\n  idle@1.0.0: {hasBin: true}\nsnapshots:\n  used@1.0.0: {}\n  idle@1.0.0: {}\n",
            ),
        ],
        name: "an npm script",
        rules: &[
            ("//app:bin", &["//app:node_modules/used"]),
            ("//app:node_modules/idle", &[]),
            ("//app:node_modules/used", &[]),
        ],
        want: "not checked: deps: idle (declared in app/package.json:5): a script in app/package.json may run it\n",
    },
    Special {
        ecosystem: Ecosystem::Npm,
        files: &[
            ("app/package.json", "{\n  \"name\": \"app\"\n}\n"),
            (
                "app/lib/package.json",
                "{\n  \"dependencies\": {\n    \"used\": \"1.0.0\",\n    \"idle\": \"1.0.0\"\n  }\n}\n",
            ),
            ("app/pnpm-workspace.yaml", "packages:\n  - lib\n"),
            (
                "app/pnpm-lock.yaml",
                "lockfileVersion: '9.0'\nimporters:\n  .: {}\n  lib:\n    dependencies:\n      used: {specifier: 1.0.0, version: 1.0.0}\n      idle: {specifier: 1.0.0, version: 1.0.0}\npackages:\n  used@1.0.0: {}\n  idle@1.0.0: {}\nsnapshots:\n  used@1.0.0: {}\n  idle@1.0.0: {}\n",
            ),
        ],
        name: "npm packages a workspace member declares",
        rules: &[
            ("//app/lib:bin", &["//app/lib:node_modules/used"]),
            ("//app/lib:node_modules/idle", &[]),
            ("//app/lib:node_modules/used", &[]),
        ],
        want: "unused: deps: idle (declared in app/lib/package.json:4): no target uses it; if needed, add //app/lib:node_modules/idle to deps or data\n",
    },
    Special {
        ecosystem: Ecosystem::Ruby,
        files: &[],
        name: "the whole bundle",
        rules: &[("//app:bin", &["@deps//:deps"])],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Ruby,
        files: &[],
        name: "the whole bundle by its canonical name",
        rules: &[("//app:bin", &["@@rules_dx++ruby+deps//:deps"])],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Ruby,
        files: &[(".bazelrc", "build --@rules_x//:gems=@deps\n")],
        name: "the whole bundle in .bazelrc",
        rules: &[("//app:bin", &["@deps//used"])],
        want: "not checked: deps: idle (declared in app/Gemfile:4): .bazelrc names it\n",
    },
    Special {
        ecosystem: Ecosystem::Uv,
        files: &[
            (
                "app/pyproject.toml",
                "[project]\nname = \"app\"\nversion = \"1\"\ndependencies = [\"used>=1\"]\n",
            ),
            (
                "app/lib/pyproject.toml",
                "[project]\nname = \"lib\"\nversion = \"1\"\ndependencies = [\n  \"extra>=1\",\n  \"idle>=1\",\n]\n",
            ),
            (
                "app/uv.lock",
                "version = 1\n\n[[package]]\nname = \"used\"\nversion = \"1\"\nsource = { registry = \"https://pypi.org/simple\" }\n\n[[package]]\nname = \"idle\"\nversion = \"1\"\nsource = { registry = \"https://pypi.org/simple\" }\n\n[[package]]\nname = \"extra\"\nversion = \"1\"\nsource = { registry = \"https://pypi.org/simple\" }\n\n[[package]]\nname = \"lib\"\nversion = \"1\"\nsource = { editable = \"lib\" }\n",
            ),
        ],
        name: "packages a member declares are neither missing nor judged",
        rules: &[
            ("//app:bin", &["@deps//used"]),
            ("//app/lib:lib", &["@deps//extra"]),
        ],
        want: "",
    },
    Special {
        ecosystem: Ecosystem::Uv,
        files: &[
            (
                "MODULE.bazel",
                r#"ext = use_extension("@rules_dx//python:extensions.bzl", "uv")
ext.project(hub_name = "deps", lock = "//app:uv.lock", pyproject = "//app:pyproject.toml")
ext.project(hub_name = "deps", lock = "//svc:uv.lock", pyproject = "//svc:pyproject.toml")
use_repo(ext, "deps")
"#,
            ),
            (
                "svc/pyproject.toml",
                "[project]\nname = \"svc\"\nversion = \"1\"\ndependencies = [\"used>=1\"]\n",
            ),
            ("svc/uv.lock", UV_LOCK),
        ],
        name: "two projects in one hub",
        rules: &[
            ("//app:bin", &["@deps//idle"]),
            ("//svc:bin", &["@deps//used", "@deps//extra"]),
        ],
        want: "missing: deps-svc: extra (used by //svc:bin); add it with `dx add` or to the manifest by hand\n",
    },
];

#[test]
fn a_package_dx_cannot_judge_by_its_label_alone_is_kept() {
    for case in SPECIAL {
        let dir = dx_test_scratch::tempdir("dx-exec-update-hub-");
        let root = dir.path();
        let row = ROWS
            .iter()
            .find(|row| row.ecosystem == case.ecosystem)
            .expect("a row");
        row.write(root, &row.repos());
        for &(path, text) in case.files {
            write_file(root, path, text);
        }
        assert_eq!(
            report(root, &all_sets(root), &GraphRules { rules: case.rules }),
            Ok(case.want.to_owned()),
            "{}",
            case.name
        );
    }
}
