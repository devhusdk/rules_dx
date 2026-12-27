use crate::{DeclaredDep, DepcheckError, HubLabels, declared};
use alloc::collections::BTreeMap;
use dx_ecosystems::{Ecosystem, Language};
use dx_path::label::Label;
use dx_test_scratch::write_file;
use serde_json::Value;
use std::fs;
use std::path::Path;

type Row = (&'static str, Option<&'static str>);

fn labels(
    ecosystem: Ecosystem,
    lock: &str,
    declared: &[DeclaredDep],
    go: &BTreeMap<&str, &str>,
) -> HubLabels {
    let path = dx_testing::resolve_runfiles(lock);
    let workspace = path
        .ancestors()
        .nth(Path::new(lock).components().count())
        .expect("workspace");
    HubLabels::read(ecosystem, workspace, lock, declared, go).expect(lock)
}

#[test]
fn a_hub_label_names_its_locked_package() {
    let go = BTreeMap::from([("github.com/google/go-cmp", "cmp_renamed")]);
    let cases: &[(Ecosystem, &str, &[Row])] = &[
        (
            Ecosystem::Terraform,
            "terraform/tests/fixtures/lock/terraform.lock.json",
            &[
                ("@hub//:null", Some("registry.terraform.io/hashicorp/null")),
                ("@hub//:random", None),
            ],
        ),
        (
            Ecosystem::Ansible,
            "ansible/tests/fixtures/collections/ansible.lock.json",
            &[
                ("@hub//ansible.posix", Some("ansible.posix")),
                ("@hub//ansible.posix:files", Some("ansible.posix")),
                ("@hub//:collections", None),
                ("@hub//:ansible.posix", None),
                ("@hub//ansible.posix_extra", None),
                ("@hub//ansible.utils", None),
            ],
        ),
        (
            Ecosystem::Bicep,
            "bicep/private/tools/lock/testdata/golden.lock.json",
            &[
                (
                    "@hub//mcr.microsoft.com/bicep/avm/res/storage/storage-account",
                    Some("mcr.microsoft.com/bicep/avm/res/storage/storage-account"),
                ),
                ("@hub//mcr.microsoft.com/bicep/avm/res/storage", None),
                (
                    "@hub//mcr.microsoft.com/bicep/avm/res/storage/storage",
                    None,
                ),
                ("@hub//:hub", None),
            ],
        ),
        (
            Ecosystem::Cabal,
            "haskell/private/tools/hlint/cabal.lock.json",
            &[
                ("@hub//:ghc-lib-parser", Some("ghc-lib-parser")),
                ("@hub//:ghc-lib-parser-ex", Some("ghc-lib-parser-ex")),
                ("@hub//:happy-lib", Some("happy-lib")),
                ("@hub//:happy-lib-lib-grammar", Some("happy-lib")),
                ("@hub//:happy-exe-happy", Some("happy")),
                ("@hub//:happy", None),
                ("@hub//:alex", None),
                ("@hub//:lens", None),
            ],
        ),
        (
            Ecosystem::Cargo,
            "rust/tests/fixtures/hello/Cargo.lock",
            &[
                ("@hub//wasm-bindgen", Some("wasm-bindgen")),
                ("@hub//wasm-bindgen:wasm-bindgen", Some("wasm-bindgen")),
                ("@hub//:wasm-bindgen", Some("wasm-bindgen")),
                ("@hub//wasm-bindgen-macro", None),
                ("@hub//serde_json-1.0.157", Some("serde_json")),
                ("@hub//syn-2.0.119:syn", Some("syn")),
                ("@hub//serde-0.0.1", None),
                ("@hub//:_workspace_deps", None),
                ("@hub//tokio", None),
            ],
        ),
        (
            Ecosystem::Composer,
            "php/tests/fixtures/composer/composer.lock.json",
            &[
                ("@hub//psr/http-factory", Some("psr/http-factory")),
                ("@hub//psr/http-message", Some("psr/http-message")),
                ("@hub//psr", None),
                ("@hub//psr/http", None),
                ("@hub//monolog/monolog", None),
            ],
        ),
        (
            Ecosystem::Cpan,
            "perl/private/tools/cpan.lock.json",
            &[
                ("@hub//Clone", Some("Clone")),
                ("@hub//Clone-PP", Some("Clone-PP")),
                ("@hub//Perl-Tidy:bin_perltidy", Some("Perl-Tidy")),
                ("@hub//:all", None),
                ("@hub//Moose", None),
            ],
        ),
        (
            Ecosystem::Dub,
            "d/tests/fixtures/dub/dub.lock.json",
            &[
                ("@hub//silly", Some("silly")),
                ("@hub//:silly", None),
                ("@hub//silly-extra", None),
                ("@hub//vibe-d", None),
            ],
        ),
        (
            Ecosystem::Fpm,
            "fortran/tests/fixtures/fpm_deps/fpm.lock.json",
            &[
                ("@hub//test-drive", Some("test-drive")),
                ("@hub//:test-drive", None),
                ("@hub//test", None),
                ("@hub//stdlib", None),
            ],
        ),
        (
            Ecosystem::Go,
            "go/private/deps/go.mod",
            &[
                (
                    "@com_github_rogpeppe_go_internal//testscript",
                    Some("github.com/rogpeppe/go-internal"),
                ),
                (
                    "@@gazelle++go_deps+in_yaml_go_yaml_v3//:yaml",
                    Some("go.yaml.in/yaml/v3"),
                ),
                ("@cmp_renamed//cmp", Some("github.com/google/go-cmp")),
                ("@com_github_google_go_cmp//cmp", None),
                (
                    "@com_github_oasdiff_yaml//:yaml",
                    Some("github.com/oasdiff/yaml"),
                ),
                (
                    "@com_github_oasdiff_yaml3//:yaml3",
                    Some("github.com/oasdiff/yaml3"),
                ),
                ("@com_github_pkg_errors//:errors", None),
                ("//cmd:lib", None),
            ],
        ),
        (
            Ecosystem::Hex,
            "elixir/private/bench/hex.lock.json",
            &[
                ("@hub//benchee", Some("benchee")),
                ("@hub//deep_merge", Some("deep_merge")),
                ("@hub//:benchee", None),
                ("@hub//deep", None),
                ("@hub//jason", None),
            ],
        ),
        (
            Ecosystem::Julia,
            "julia/private/tools/Manifest.bazel.json",
            &[
                ("@hub//:JuliaSyntax", Some("JuliaSyntax")),
                ("@hub//:JSON", Some("JSON")),
                ("@hub//:JSONRPC", Some("JSONRPC")),
                ("@hub//:hub", None),
                ("@hub//:Plots", None),
            ],
        ),
        (
            Ecosystem::LuaRocks,
            "lua/tests/luarocks/luarocks.lock.json",
            &[
                ("@hub//inspect", Some("inspect")),
                ("@hub//:inspect", None),
                ("@hub//inspector", None),
                ("@hub//luasocket", None),
            ],
        ),
        (
            Ecosystem::Maven,
            "java/private/deps/maven_install.json",
            &[
                ("@hub//:junit_junit", Some("junit:junit")),
                (
                    "@hub//:io_netty_netty_transport",
                    Some("io.netty:netty-transport"),
                ),
                (
                    "@hub//:io_netty_netty_transport_native_epoll",
                    Some("io.netty:netty-transport-native-epoll"),
                ),
                (
                    "@hub//:io_netty_netty_transport_native_epoll_linux_x86_64",
                    Some("io.netty:netty-transport-native-epoll"),
                ),
                ("@hub//:defs.bzl", None),
                ("@hub//:org_example_absent", None),
            ],
        ),
        (
            Ecosystem::Npm,
            "deploy/private/sbom_demo/pnpm-lock.yaml",
            &[
                (
                    "//deploy/private/sbom_demo:node_modules/is-odd",
                    Some("is-odd"),
                ),
                (
                    "//deploy/private/sbom_demo:node_modules/is-odd/dir",
                    Some("is-odd"),
                ),
                ("//deploy/private/sbom_demo:node_modules/pad", Some("pad")),
                (
                    "//deploy/private/sbom_demo:node_modules/left-pad",
                    Some("left-pad"),
                ),
                (
                    "//deploy/private/sbom_demo:.aspect_rules_js/node_modules/left-pad@1.3.0",
                    Some("pad"),
                ),
                (
                    "//deploy/private/sbom_demo:.aspect_rules_js/node_modules/left-pad@0.0.1",
                    Some("left-pad"),
                ),
                (
                    "//deploy/private/sbom_demo:.aspect_rules_js/node_modules/@emotion+use-insertion-effect-with-fallbacks@1.2.0_react_19.1.0/pkg",
                    Some("@emotion/use-insertion-effect-with-fallbacks"),
                ),
                ("//deploy/private/sbom_demo:node_modules", None),
                ("//deploy/private/sbom_demo:node_modules/@emotion", None),
                ("//deploy/private/sbom_demo:node_modules/is", None),
                (
                    "//deploy/private/sbom_demo:.aspect_rules_js/node_modules",
                    None,
                ),
                (
                    "//deploy/private/sbom_demo:.aspect_rules_js/node_modules/is-od@1.0.0",
                    None,
                ),
                ("//deploy/private/sbom_demo:app", None),
                ("//:node_modules/is-odd", None),
            ],
        ),
        (
            Ecosystem::Nuget,
            "dotnet/private/deps/nuget.lock.json",
            &[
                ("@hub//nunit", Some("NUnit")),
                ("@hub//nunitlite", Some("NUnitLite")),
                (
                    "@hub//coverlet.console/tools:coverlet",
                    Some("coverlet.console"),
                ),
                ("@hub//:hub", None),
                ("@hub//serilog", None),
            ],
        ),
        (
            Ecosystem::Opam,
            "ocaml/tests/fixtures/ocaml_app/opam.lock.json",
            &[
                ("@hub//astring", Some("astring")),
                ("@hub//:astring", None),
                ("@hub//astring-extra", None),
                ("@hub//lwt", None),
            ],
        ),
        (
            Ecosystem::PowerShell,
            "powershell/private/deps/powershell.lock.json",
            &[
                ("@hub//Pester", Some("Pester")),
                ("@hub//:Pester", None),
                ("@hub//PesterExtra", None),
                ("@hub//PSReadLine", None),
            ],
        ),
        (
            Ecosystem::Pub,
            "flutter/tests/fixtures/flutter_app/pubspec.lock",
            &[
                ("@hub//:leak_tracker", Some("leak_tracker")),
                ("@hub//:leak_tracker_testing", Some("leak_tracker_testing")),
                ("@hub//:hub", None),
                ("@hub//:leak", None),
            ],
        ),
        (
            Ecosystem::Ruby,
            "ruby/private/quality/rubocop/ruby.lock.json",
            &[
                ("@hub//rubocop", Some("rubocop")),
                ("@hub//rubocop-ast", Some("rubocop-ast")),
                ("@hub//:rubocop-ast-1.54.0", Some("rubocop-ast")),
                ("@hub//bin:rubocop", Some("rubocop")),
                ("@hub//bin:ruby-parse", None),
                ("@hub//:hub", None),
                ("@hub//rails", None),
            ],
        ),
        (
            Ecosystem::SwiftPm,
            "swift/tests/fixtures/swift_app/swiftpm.lock.json",
            &[
                (
                    "@hub//swift-argument-parser:ArgumentParser",
                    Some("swift-argument-parser"),
                ),
                ("@hub//:swift-argument-parser", None),
                ("@hub//swift-argument:ArgumentParser", None),
                ("@hub//swift-log:Logging", None),
            ],
        ),
        (
            Ecosystem::Uv,
            "python/tests/fixtures/hello/uv.lock",
            &[
                ("@hub//pytest", Some("pytest")),
                ("@hub//pytest_benchmark", Some("pytest-benchmark")),
                ("@hub//pytest_benchmark:whl", Some("pytest-benchmark")),
                ("@hub//dep_group:dep_group", None),
                ("@hub//requests", None),
            ],
        ),
        (
            Ecosystem::Zig,
            "zig/tests/fixtures/zig_deps/zig.lock.json",
            &[
                ("@hub//clap", Some("clap")),
                ("@hub//:clap", None),
                ("@hub//clapper", None),
                ("@hub//zli", None),
            ],
        ),
    ];
    for &(ecosystem, lock, rows) in cases {
        let table = labels(ecosystem, lock, &[], &go);
        for &(text, package) in rows {
            let label = Label::parse(text).expect(text);
            assert_eq!(table.package(&label), package, "{ecosystem:?} {text}");
        }
    }
}

#[test]
fn a_crate_label_names_the_package_that_its_alias_builds() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    write_file(
        dir.path(),
        "Cargo.lock",
        concat!(
            "version = 4\n",
            "[[package]]\nname = \"app\"\nversion = \"0.1.0\"\n",
            "dependencies = [\"bar\", \"direct\", \"other\", \"ripgrep\", \"Upper\"]\n",
            "[[package]]\nname = \"bar\"\nversion = \"1.0.0\"\n",
            "source = \"sparse+https://index.example/\"\ndependencies = [\"foo\"]\n",
            "[[package]]\nname = \"direct\"\nversion = \"1.0.0\"\nsource = \"sparse+https://index.example/\"\n",
            "[[package]]\nname = \"foo\"\nversion = \"2.0.0\"\nsource = \"sparse+https://index.example/\"\n",
            "[[package]]\nname = \"other\"\nversion = \"1.0.0\"\nsource = \"sparse+https://index.example/\"\n",
            "[[package]]\nname = \"ripgrep\"\nversion = \"14.0.0\"\nsource = \"sparse+https://index.example/\"\n",
            "[[package]]\nname = \"Upper\"\nversion = \"1.0.0\"\nsource = \"sparse+https://index.example/\"\n",
        ),
    );
    write_file(
        dir.path(),
        "a/Cargo.toml",
        concat!(
            "[dependencies]\n",
            "direct = \"1\"\n",
            "foo = { package = \"bar\", version = \"1\" }\n",
            "split = { package = \"bar\", version = \"1\" }\n",
            "unlocked = { package = \"absent\", version = \"1\" }\n",
            "upper = { package = \"Upper\", version = \"1\" }\n",
        ),
    );
    write_file(
        dir.path(),
        "b/Cargo.toml",
        concat!(
            "[dependencies]\n",
            "direct = { package = \"bar\", version = \"1\" }\n",
            "ripgrep = \"14\"\n",
            "split = { package = \"other\", version = \"1\" }\n",
        ),
    );
    let deps: Vec<DeclaredDep> = ["a/Cargo.toml", "b/Cargo.toml"]
        .into_iter()
        .flat_map(|manifest| declared(Language::Rust, &dir.path().join(manifest)).expect(manifest))
        .collect();
    let table = HubLabels::read(
        Ecosystem::Cargo,
        dir.path(),
        "Cargo.lock",
        &deps,
        &BTreeMap::new(),
    )
    .expect("labels");
    let rows: &[Row] = &[
        ("@hub//bar", Some("bar")),
        ("@hub//foo", Some("bar")),
        ("@hub//:foo", Some("bar")),
        ("@hub//foo-2.0.0", Some("foo")),
        ("@hub//direct", Some("direct")),
        ("@hub//split", None),
        ("@hub//unlocked", None),
        ("@hub//upper", Some("Upper")),
        ("@hub//ripgrep__rg", Some("ripgrep")),
        ("@hub//:ripgrep__rg", Some("ripgrep")),
        ("@hub//ripgrep-14.0.0__rg", Some("ripgrep")),
        ("@hub//absent__rg", None),
    ];
    for &(text, package) in rows {
        let label = Label::parse(text).expect(text);
        assert_eq!(table.package(&label), package, "{text}");
    }
}

fn attribute<'rule>(rule: &'rule Value, name: &str) -> Option<&'rule Value> {
    rule["attribute"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|attribute| attribute["name"] == name)
}

fn strings<'rule>(rule: &'rule Value, name: &str) -> impl Iterator<Item = &'rule str> {
    attribute(rule, name)
        .and_then(|found| found["stringListValue"].as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn string<'rule>(rule: &'rule Value, name: &str) -> Option<&'rule str> {
    attribute(rule, name)?["stringValue"]
        .as_str()
        .filter(|value| !value.is_empty())
}

fn built_package(rules: &BTreeMap<String, Value>, label: &str) -> Option<String> {
    let rule = rules.get(label)?;
    let next = match rule["ruleClass"].as_str()? {
        "java_plugin" => strings(rule, "deps").next(),
        "npm_link_package_store" if string(rule, "package").is_none() => string(rule, "src"),
        _ => string(rule, "actual"),
    };
    if let Some(built) = next {
        return built_package(rules, built);
    }
    let package = strings(rule, "tags")
        .find_map(|tag| tag.strip_prefix("crate-name=").map(str::to_owned))
        .or_else(|| string(rule, "package").map(str::to_owned))
        .or_else(|| {
            let mut parts = string(rule, "maven_coordinates")?.split(':');
            let group = parts.next()?;
            let group = group.strip_prefix("original_").unwrap_or(group);
            Some(format!("{group}:{}", parts.next()?))
        });
    assert!(package.is_some(), "{label} names no package: {rule}");
    package
}

#[test]
fn every_target_of_a_generated_hub_names_the_package_it_builds() {
    let crates = declared(
        Language::Rust,
        &dx_testing::resolve_runfiles("rust/private/quality/tools/Cargo.toml"),
    )
    .expect("manifest");
    for (ecosystem, lock, hub, targets, deps) in [
        (
            Ecosystem::Cargo,
            "rust/private/quality/tools/Cargo.lock",
            "dx_quality_crates//",
            "cli/depcheck/cargo_hub_targets",
            crates.as_slice(),
        ),
        (
            Ecosystem::Maven,
            "java/private/deps/maven_install.json",
            "maven//",
            "cli/depcheck/maven_hub_targets",
            &[],
        ),
        (
            Ecosystem::Npm,
            "javascript/tests/fixtures/node_app/pnpm-lock.yaml",
            "//javascript/tests/fixtures/node_app:",
            "cli/depcheck/npm_hub_targets",
            &[],
        ),
    ] {
        let table = labels(ecosystem, lock, deps, &BTreeMap::new());
        let text = fs::read_to_string(dx_testing::resolve_runfiles(targets)).expect(targets);
        let rules: BTreeMap<String, Value> = text
            .lines()
            .map(|line| {
                let mut target: Value = serde_json::from_str(line).expect(line);
                let rule = target["rule"].take();
                (rule["name"].as_str().expect(line).to_owned(), rule)
            })
            .collect();
        let built: Vec<(&str, String)> = rules
            .keys()
            .filter(|label| {
                label.split_once("//").is_some_and(|(repository, _)| {
                    let name_at = repository.rfind(['@', '+']).map_or(0, |at| at + 1);
                    label[name_at..].starts_with(hub)
                })
            })
            .filter_map(|label| Some((label.as_str(), built_package(&rules, label)?)))
            .collect();
        assert!(!built.is_empty(), "{targets} has no target of {hub}");
        let wrong: Vec<_> = built
            .iter()
            .filter_map(|(target, package)| {
                let label = Label::parse(target).expect(target);
                let named = table.package(&label);
                (named != Some(package.as_str())).then_some((target, package, named))
            })
            .collect();
        assert!(wrong.is_empty(), "{ecosystem:?}: {wrong:#?}");
    }
}

#[test]
fn a_shortened_store_entry_names_a_package_only_when_one_fits() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    write_file(
        dir.path(),
        "pnpm-lock.yaml",
        "lockfileVersion: '9.0'\npackages:\n  '@scope/plugin-one@1.0.0': {}\n  '@scope/plugin-one-more@1.0.0': {}\n",
    );
    let table = HubLabels::read(
        Ecosystem::Npm,
        dir.path(),
        "pnpm-lock.yaml",
        &[],
        &BTreeMap::new(),
    )
    .expect("labels");
    for (entry, package) in [
        ("@scope+plugin-one-mo_123", Some("@scope/plugin-one-more")),
        (
            "@scope+plugin-one-mo_123/pkg",
            Some("@scope/plugin-one-more"),
        ),
        ("@scope+plugin-one_123", None),
        ("@scope+other_123", None),
    ] {
        let text = format!("//:.aspect_rules_js/node_modules/{entry}");
        let label = Label::parse(&text).expect("label");
        assert_eq!(table.package(&label), package, "{text}");
    }
}

#[test]
fn an_importer_beside_the_lock_links_into_its_own_package() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    write_file(
        dir.path(),
        "web/pnpm-lock.yaml",
        "lockfileVersion: '9.0'\nimporters:\n  ../app:\n    dependencies:\n      a: {specifier: ^1.0.0, version: 1.0.0}\npackages:\n  a@1.0.0: {}\n",
    );
    let table = HubLabels::read(
        Ecosystem::Npm,
        dir.path(),
        "web/pnpm-lock.yaml",
        &[],
        &BTreeMap::new(),
    )
    .expect("labels");
    let label = Label::parse("//app:node_modules/a").expect("label");
    assert_eq!(table.package(&label), Some("a"));
}

#[test]
fn a_lock_that_cannot_be_read_is_an_error_and_not_an_empty_table() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    for (ecosystem, text) in [
        (Ecosystem::Cabal, "{}"),
        (Ecosystem::Cabal, r#"{"packages": {}}"#),
        (Ecosystem::Cabal, r#"{"packages": [{"name": "a"}]}"#),
        (Ecosystem::Cabal, r#"{"packages": [{"name": 1}]}"#),
        (Ecosystem::Go, "require ("),
        (Ecosystem::Julia, "[]"),
        (Ecosystem::Maven, "{}"),
        (Ecosystem::Maven, r#"{"artifacts": {"junit": {}}}"#),
        (Ecosystem::Nuget, r#"{"packages": {}}"#),
    ] {
        write_file(dir.path(), "lock", text);
        let read = HubLabels::read(ecosystem, dir.path(), "lock", &[], &BTreeMap::new());
        assert!(
            matches!(
                read,
                Err(DepcheckError::LockParse(_) | DepcheckError::LockFile(_))
            ),
            "{ecosystem:?} {text}: {read:?}"
        );
    }
    let absent = HubLabels::read(Ecosystem::Zig, dir.path(), "absent", &[], &BTreeMap::new());
    assert!(
        matches!(absent, Err(DepcheckError::LockIo(_))),
        "{absent:?}"
    );
}

#[test]
fn maven_coordinates_that_share_a_label_are_twins() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    write_file(
        dir.path(),
        "lock",
        r#"{"artifacts": {"a.b:c": {"version": "1"}, "a_b:c": {"version": "2"}, "d:e": {"version": "1"}}}"#,
    );
    let table = HubLabels::read(Ecosystem::Maven, dir.path(), "lock", &[], &BTreeMap::new())
        .expect("labels");
    for (package, twins) in [
        ("a.b:c", &["a_b:c"][..]),
        ("a_b:c", &["a.b:c"][..]),
        ("d:e", &[][..]),
    ] {
        assert_eq!(table.twins(package).collect::<Vec<_>>(), twins, "{package}");
    }
}
