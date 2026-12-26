use crate::{DepcheckError, HubLabels};
use alloc::collections::BTreeMap;
use dx_ecosystems::Ecosystem;
use dx_path::label::Label;
use dx_test_scratch::write_file;
use std::path::Path;

type Row = (&'static str, Option<&'static str>);

fn labels(ecosystem: Ecosystem, lock: &str, go: &BTreeMap<&str, &str>) -> HubLabels {
    let path = dx_testing::resolve_runfiles(lock);
    let workspace = path
        .ancestors()
        .nth(Path::new(lock).components().count())
        .expect("workspace");
    HubLabels::read(ecosystem, workspace, lock, go).expect(lock)
}

#[test]
fn a_hub_label_names_its_locked_package() {
    let go = BTreeMap::from([("github.com/google/go-cmp", "cmp_renamed")]);
    let cases: &[(Ecosystem, &str, &[Row])] = &[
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
                ("@hub//serde", Some("serde")),
                ("@hub//serde:serde", Some("serde")),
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
                ("@hub//penlight", None),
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
                (
                    "//deploy/private/sbom_demo:node_modules/pad",
                    Some("left-pad"),
                ),
                (
                    "//deploy/private/sbom_demo:.aspect_rules_js/node_modules/left-pad@1.3.0",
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
                (
                    "@hub.docs_fsharp//fsharp.formatting",
                    Some("FSharp.Formatting"),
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
            "ruby/private/deps/ruby.lock.json",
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
        let table = labels(ecosystem, lock, &go);
        for &(text, package) in rows {
            let label = Label::parse(text).expect(text);
            assert_eq!(table.package(&label), package, "{ecosystem:?} {text}");
        }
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
        (Ecosystem::Nuget, r#"{"packages": []}"#),
    ] {
        write_file(dir.path(), "lock", text);
        let read = HubLabels::read(ecosystem, dir.path(), "lock", &BTreeMap::new());
        assert!(
            matches!(read, Err(DepcheckError::LockParse(_))),
            "{ecosystem:?} {text}: {read:?}"
        );
    }
    let absent = HubLabels::read(Ecosystem::Zig, dir.path(), "absent", &BTreeMap::new());
    assert!(
        matches!(absent, Err(DepcheckError::LockIo(_))),
        "{absent:?}"
    );
}
