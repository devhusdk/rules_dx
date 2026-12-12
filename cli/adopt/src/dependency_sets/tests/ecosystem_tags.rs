use super::found;
use crate::dependency_sets::layouts::{check_ansible_layout, check_julia_layout};
use crate::dependency_sets::{Ecosystem, HexBackend, ResolvedSet, discover, hex_backend};
use std::fs;

#[test]
fn ansible_and_bicep_tags_become_sets() {
    let module = "ansible = use_extension(\"//ansible:extensions.bzl\", \"ansible\")\nansible.lock(name = \"cols\", lock = \"//play:ansible.lock.json\")\nbicep = use_extension(\"//bicep:extensions.bzl\", \"bicep\")\nbicep.lock(name = \"bicep\", lock = \"//infra:bicep.lock.json\")\n";
    let registry = found(module, &[]);
    let cols = registry.find("cols").expect("set");
    assert_eq!(cols.ecosystem, Ecosystem::Ansible);
    assert_eq!(cols.manifests, ["play/requirements.yml"]);
    assert_eq!(cols.locks, ["play/ansible.lock.json"]);
    check_ansible_layout(&ResolvedSet::of(cols)).unwrap();
    let bicep = registry.find("bicep").expect("set");
    assert_eq!(bicep.ecosystem, Ecosystem::Bicep);
    assert_eq!(bicep.manifests, ["infra/*.bicep"]);
    assert_eq!(bicep.locks, ["infra/bicep.lock.json"]);
    assert_eq!(Ecosystem::parse("bicep"), Some(Ecosystem::Bicep));
    assert_eq!(Ecosystem::Ansible.supported_update(), "update");
}

#[test]
fn zig_locks_become_zig_sets() {
    let module = "zig = use_extension(\"@rules_dx//zig:extensions.bzl\", \"zig\")\nzig.lock(name = \"zig_pkgs\", lock = \"//app:zig.lock.json\")\n";
    let read = |_: &str| Err("none".to_owned());
    let registry = discover(module, &read)
        .expect("discovers")
        .expect("registry");
    let set = registry.find("zig_pkgs").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Zig);
    assert_eq!(set.manifests, ["app/build.zig.zon"]);
    assert_eq!(set.locks, ["app/zig.lock.json"]);
    assert_eq!(Ecosystem::parse("zig"), Some(Ecosystem::Zig));
}

#[test]
fn swiftpm_lock_tags_become_swiftpm_sets() {
    let module = "swiftpm = use_extension(\"@rules_dx//swift:extensions.bzl\", \"swiftpm\")\nswiftpm.lock(name = \"swiftpm\", lock = \"//app:swiftpm.lock.json\")\n";
    let registry = discover(module, &|_: &str| Err("none".to_owned()))
        .expect("discovers")
        .expect("registry");
    let set = registry.find("swiftpm").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::SwiftPm);
    assert_eq!(set.manifests, ["app/Package.swift"]);
    assert_eq!(set.locks, ["app/Package.resolved", "app/swiftpm.lock.json"]);
}

#[test]
fn julia_from_manifest_tags_become_julia_sets() {
    let module = "pkg = use_extension(\"@rules_julia//julia/pkg:extensions.bzl\", \"pkg\")\npkg.from_manifest(name = \"jl_deps\", lockfile = \"//third_party/julia:Manifest.bazel.json\")\n";
    let registry = discover(module, &|_: &str| Err("none".to_owned()))
        .expect("discovers")
        .expect("registry");
    let set = registry.find("jl_deps").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Julia);
    assert_eq!(set.manifests, ["third_party/julia/Project.toml"]);
    assert_eq!(
        set.locks,
        [
            "third_party/julia/Manifest.toml",
            "third_party/julia/Manifest.bazel.json"
        ]
    );
}

#[test]
fn julia_layout_needs_both_locks_to_name_the_same_versions() {
    let scratch = dx_test_scratch::tempdir("dx-julia-layout-");
    let dir = scratch.path().to_path_buf();
    let manifest = "manifest_format = \"2.1\"\n[[deps.Glob]]\ngit-tree-sha1 = \"4df9f7e06108728ebf00a0a11edee4b29a482bb2\"\nversion = \"1.3.1\"\n[[deps.Dates]]\nuuid = \"x\"\nversion = \"1.11.0\"\n";
    fs::write(dir.join("Manifest.toml"), manifest).expect("write");
    fs::write(
        dir.join("Manifest.bazel.json"),
        "{\"Glob\": {\"version\": \"1.3.1\"}}",
    )
    .expect("write");
    let set = ResolvedSet {
        dir: ".".to_owned(),
        ecosystem: Ecosystem::Julia,
        locks: vec!["Manifest.toml".to_owned(), "Manifest.bazel.json".to_owned()],
        manifests: vec!["Project.toml".to_owned()],
        name: "jl".to_owned(),
        repository: None,
    };
    check_julia_layout(&dir, &set).unwrap();
    fs::write(
        dir.join("Manifest.bazel.json"),
        "{\"Glob\": {\"version\": \"1.3.0\"}}",
    )
    .expect("write");
    let message = check_julia_layout(&dir, &set).unwrap_err().to_string();
    assert!(message.contains("Glob 1.3.0"), "{message}");
}

#[test]
fn pub_locks_become_pub_sets() {
    let module = "pub = use_extension(\"@rules_dart//dart/pub:extensions.bzl\", \"pub\")\npub.from_lock(name = \"dart_deps\", lock = \"//third_party/dart:pubspec.lock\")\n";
    let registry = discover(module, &|_: &str| Err("none".to_owned()))
        .expect("discovers")
        .expect("registry");
    let set = registry.find("dart_deps").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Pub);
    assert_eq!(set.manifests, ["third_party/dart/pubspec.yaml"]);
    assert_eq!(set.locks, ["third_party/dart/pubspec.lock"]);
}

#[test]
fn elixir_mix_tags_become_hex_sets() {
    let module = "hex = use_extension(\"//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"deps\", lock = \"//third_party/elixir:hex.lock.json\")\n";
    let registry = discover(module, &|_: &str| Err("none".to_owned()))
        .expect("discovers")
        .expect("registry");
    let set = registry.find("deps").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Hex);
    assert_eq!(set.manifests, ["third_party/elixir/mix.exs"]);
    assert_eq!(
        set.locks,
        [
            "third_party/elixir/mix.lock",
            "third_party/elixir/hex.lock.json"
        ]
    );
}

#[test]
fn a_hex_lock_beside_rebar_config_becomes_a_rebar_set() {
    let module = "hex = use_extension(\"//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"erl\", lock = \"//erl:hex.lock.json\")\n";
    let registry = found(module, &[("erl/rebar.config", "{deps, []}.\n")]);
    let set = registry.find("erl").expect("set");
    assert_eq!(set.manifests, ["erl/rebar.config"]);
    assert_eq!(set.locks, ["erl/rebar.lock", "erl/hex.lock.json"]);
    assert_eq!(
        hex_backend(&ResolvedSet::of(set)),
        Ok(Some(HexBackend::Rebar3))
    );
}

#[test]
fn the_repos_own_dart_hub_becomes_a_pub_set() {
    let module = "pub = use_extension(\"//dart:extensions.bzl\", \"pub\", dev_dependency = True)\npub.from_lock(name = \"dx_dart_deps\", lock = \"//third_party/dart:pubspec.lock\")\n";
    let registry = discover(module, &|_: &str| Err("none".to_owned()))
        .expect("discovers")
        .expect("registry");
    let set = registry.find("dx_dart_deps").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Pub);
    assert_eq!(set.locks, ["third_party/dart/pubspec.lock"]);
}

#[test]
fn ruby_lock_tags_become_ruby_sets() {
    let module = "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//r:ruby.lock.json\")\n";
    let registry = found(module, &[]);
    let set = registry.find("gems").expect("gems");
    assert_eq!(set.ecosystem, Ecosystem::Ruby);
    assert_eq!(set.manifests, ["r/Gemfile"]);
    assert_eq!(set.locks, ["r/ruby.lock.json", "r/Gemfile.lock"]);
}
#[test]
fn nuget_lock_tags_become_the_nuget_set() {
    let module = "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\", lock = \"//third_party/dotnet:nuget.lock.json\")\n";
    let registry = found(module, &[]);
    let set = registry.find("nuget").expect("nuget");
    assert_eq!(set.ecosystem, Ecosystem::Nuget);
    assert_eq!(set.manifests, ["third_party/dotnet/paket.dependencies"]);
    assert_eq!(
        set.locks,
        [
            "third_party/dotnet/nuget.lock.json",
            "third_party/dotnet/paket.lock",
        ]
    );
}
