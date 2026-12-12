use super::support::{
    assert_unused_and_missing, consistency, consistency_code, testdata_root, unused_and_missing,
};
use crate::{find_missing, find_unused, parse_ansible_lock};
use dx_ecosystems::Language;

#[test]
fn ansible_fixture_checks_the_lock_and_reports_the_missing_collection() {
    assert_eq!(consistency(Language::Ansible, "mixed"), 0);
    let base = testdata_root().join("ansible/mixed");
    let lock = parse_ansible_lock(&base.join("ansible.lock.json")).expect("parse");
    assert_eq!(lock["community.docker"], "3.10.0");
    let (unused, missing) = unused_and_missing(Language::Ansible);
    assert_eq!(unused, ["community.general"]);
    assert_eq!(missing, ["community.docker"]);
}

#[test]
fn d_fixture_reports_unused_and_missing() {
    assert_unused_and_missing(
        Language::Dlang,
        &["mir-algorithm"],
        &[("silly", "source/app.d", 5)],
    );
}

#[test]
fn dart_fixture_reports_the_unused_and_the_missing_package() {
    let app = testdata_root().join("dart/app");
    let manifest = app.join("pubspec.yaml");
    let lock = app.join("pubspec.lock");
    let unused = find_unused(Language::Dart, &manifest, &app, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, vec!["intl"]);
    assert_eq!(unused[0].line, 9);
    let missing = find_missing(Language::Dart, &manifest, &lock, &app, &[]).expect("missing");
    let got: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(got, vec![("http_parser", "lib/app.dart", 3)]);
    assert_eq!(consistency_code(&manifest, &lock), 0);
}

#[test]
fn elixir_reports_the_unused_and_the_missing_dep() {
    let (unused, missing) = unused_and_missing(Language::Elixir);
    assert_eq!(unused, ["telemetry"]);
    assert_eq!(missing, ["plug"]);
    assert_eq!(consistency(Language::Elixir, "mixed"), 0);
}

#[test]
fn erlang_reports_the_unused_and_the_missing_dep() {
    let (unused, missing) = unused_and_missing(Language::Erlang);
    assert_eq!(unused, ["hackney"]);
    assert_eq!(missing, ["ranch"]);
    assert_eq!(consistency(Language::Erlang, "mixed"), 0);
}

#[test]
fn fortran_fixture_reports_unused_and_missing() {
    assert_unused_and_missing(
        Language::Fortran,
        &["json-fortran"],
        &[("fftpack", "src/hello.f90", 3)],
    );
}

#[test]
fn haskell_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("haskell/mixed");
    let manifest = base.join("hello.cabal");
    let lock = base.join("cabal.project.freeze");
    assert_eq!(consistency(Language::Haskell, "mixed"), 0);
    let unused = find_unused(Language::Haskell, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["aeson"]);
    let missing = find_missing(Language::Haskell, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("bytestring", "src/Hello.hs", 3)]);
}

#[test]
fn julia_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("julia/mixed");
    let manifest = base.join("Project.toml");
    let lock = base.join("Manifest.toml");
    assert_eq!(consistency(Language::Julia, "mixed"), 0);
    let unused = find_unused(Language::Julia, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["CSV"]);
    let missing = find_missing(Language::Julia, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("Known", "src/Hello.jl", 3)]);
}

#[test]
fn lua_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("lua/mixed");
    let manifest = base.join("mixed-1.0-1.rockspec");
    let lock = base.join("luarocks.lock.json");
    assert_eq!(consistency(Language::Lua, "mixed"), 0);
    let unused = find_unused(Language::Lua, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["penlight"]);
    let missing = find_missing(Language::Lua, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("lpeg", "src/mixed.lua", 3)]);
}

#[test]
fn ocaml_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("ocaml/mixed");
    let manifest = base.join("project.opam");
    let lock = base.join("opam.locked");
    assert_eq!(consistency(Language::Ocaml, "mixed"), 0);
    let unused = find_unused(Language::Ocaml, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["cmdliner"]);
    let missing = find_missing(Language::Ocaml, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("yojson", "bin/dune", 3)]);
}

#[test]
fn perl_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("perl/mixed");
    let manifest = base.join("cpanfile");
    let lock = base.join("cpanfile.snapshot");
    assert_eq!(consistency(Language::Perl, "mixed"), 0);
    let unused = find_unused(Language::Perl, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["Text::CSV"]);
    let missing = find_missing(Language::Perl, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("Try::Tiny", "lib/Hello.pm", 3)]);
}

#[test]
fn php_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("php/mixed");
    let manifest = base.join("composer.json");
    let lock = base.join("composer.lock");
    assert_eq!(consistency(Language::Php, "mixed"), 0);
    let unused = find_unused(Language::Php, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["guzzlehttp/guzzle"]);
    let missing = find_missing(Language::Php, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("psr/log", "src/Hello.php", 5)]);
}

#[test]
fn powershell_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("powershell/mixed");
    let manifest = base.join("Hello.psd1");
    let lock = base.join("powershell.lock.json");
    assert_eq!(consistency(Language::Powershell, "mixed"), 0);
    let unused = find_unused(Language::Powershell, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["PSReadLine"]);
    let missing =
        find_missing(Language::Powershell, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("known", "src/Hello.psm1", 2)]);
}

#[test]
fn swift_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("swift/mixed");
    let manifest = base.join("Package.swift");
    let lock = base.join("Package.resolved");
    assert_eq!(consistency(Language::Swift, "mixed"), 0);
    let unused = find_unused(Language::Swift, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["Vapor"]);
    let missing = find_missing(Language::Swift, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("Alamofire", "Sources/App/main.swift", 1)]);
}

#[test]
fn zig_fixture_reports_unused_and_missing() {
    let base = testdata_root().join("zig/mixed");
    let manifest = base.join("build.zig.zon");
    let lock = base.join("zig.lock.json");
    assert_eq!(consistency(Language::Zig, "mixed"), 0);
    let unused = find_unused(Language::Zig, &manifest, &base, &[]).expect("unused");
    let names: Vec<&str> = unused.iter().map(|dep| dep.name.as_str()).collect();
    assert_eq!(names, ["clap"]);
    let missing = find_missing(Language::Zig, &manifest, &lock, &base, &[]).expect("missing");
    let found: Vec<(&str, &str, usize)> = missing
        .iter()
        .map(|dep| (dep.name.as_str(), dep.file.as_str(), dep.line))
        .collect();
    assert_eq!(found, [("known", "src/main.zig", 2)]);
}
