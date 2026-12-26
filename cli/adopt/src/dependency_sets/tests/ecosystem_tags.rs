use super::found;
use crate::dependency_sets::layouts::{check_ansible_layout, check_julia_layout};
use crate::dependency_sets::{
    DependencySetsError, Ecosystem, HexBackend, ResolvedSet, hex_backend,
};
use dx_testing::cli::strings;
use std::fs;

struct HubTag {
    ecosystem: Ecosystem,
    files: &'static [(&'static str, &'static str)],
    locks: &'static [&'static str],
    manifests: &'static [&'static str],
    module: [&'static str; 2],
    set: &'static str,
}

const HUB_TAGS: &[HubTag] = &[
    HubTag {
        ecosystem: Ecosystem::Ansible,
        files: &[],
        locks: &["play/ansible.lock.json"],
        manifests: &["play/requirements.yml"],
        module: [
            r#"ansible = use_extension("//ansible:extensions.bzl", "ansible")"#,
            r#"ansible.lock(name = "cols", lock = "//play:ansible.lock.json")"#,
        ],
        set: "cols",
    },
    HubTag {
        ecosystem: Ecosystem::Bicep,
        files: &[
            ("infra/main.bicep", ""),
            ("infra/net.bicep", ""),
            ("infra/sub/other.bicep", ""),
        ],
        locks: &["infra/bicep.lock.json"],
        manifests: &["infra/main.bicep", "infra/net.bicep"],
        module: [
            r#"bicep = use_extension("//bicep:extensions.bzl", "bicep")"#,
            r#"bicep.lock(name = "bicep", lock = "//infra:bicep.lock.json")"#,
        ],
        set: "bicep",
    },
    HubTag {
        ecosystem: Ecosystem::Cabal,
        files: &[("hs/stack.yaml.lock", "packages: []\n")],
        locks: &[
            "hs/cabal.project.freeze",
            "hs/cabal.lock.json",
            "hs/stack.yaml.lock",
        ],
        manifests: &["hs/cabal.project"],
        module: [
            r#"cabal = use_extension("//haskell:extensions.bzl", "cabal")"#,
            r#"cabal.lock(name = "hackage", lock = "//hs:cabal.lock.json")"#,
        ],
        set: "hackage",
    },
    HubTag {
        ecosystem: Ecosystem::Cabal,
        files: &[],
        locks: &[
            "third_party/cabal.project.freeze",
            "third_party/cabal.lock.json",
        ],
        manifests: &["third_party/cabal.project"],
        module: [
            r#"cabal = use_extension("//haskell:extensions.bzl", "cabal")"#,
            r#"cabal.lock(name = "hackage", lock = "//third_party:cabal.lock.json")"#,
        ],
        set: "hackage",
    },
    HubTag {
        ecosystem: Ecosystem::Composer,
        files: &[],
        locks: &["php/composer.lock.json", "php/composer.lock"],
        manifests: &["php/composer.json"],
        module: [
            r#"composer = use_extension("@rules_dx//php:extensions.bzl", "composer")"#,
            r#"composer.lock(name = "vendor", lock = "//php:composer.lock.json")"#,
        ],
        set: "vendor",
    },
    HubTag {
        ecosystem: Ecosystem::Dub,
        files: &[("d/dub.sdl", "")],
        locks: &["d/dub.lock.json", "d/dub.selections.json"],
        manifests: &["d/dub.sdl"],
        module: [
            r#"dub = use_extension("@rules_dx//d:extensions.bzl", "dub")"#,
            r#"dub.lock(name = "dub_deps", lock = "//d:dub.lock.json")"#,
        ],
        set: "dub_deps",
    },
    HubTag {
        ecosystem: Ecosystem::Fpm,
        files: &[],
        locks: &["f/fpm.lock.json"],
        manifests: &["f/fpm.toml"],
        module: [
            r#"fpm = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")"#,
            r#"fpm.lock(name = "fpm_deps", lock = "//f:fpm.lock.json")"#,
        ],
        set: "fpm_deps",
    },
    HubTag {
        ecosystem: Ecosystem::Go,
        files: &[],
        locks: &["third_party/go/go.sum"],
        manifests: &["third_party/go/go.mod"],
        module: [
            r#"go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")"#,
            r#"go_deps.from_file(go_mod = "//third_party/go:go.mod")"#,
        ],
        set: "go",
    },
    HubTag {
        ecosystem: Ecosystem::Hex,
        files: &[],
        locks: &[
            "third_party/elixir/mix.lock",
            "third_party/elixir/hex.lock.json",
        ],
        manifests: &["third_party/elixir/mix.exs"],
        module: [
            r#"hex = use_extension("//elixir:extensions.bzl", "hex")"#,
            r#"hex.lock(name = "deps", lock = "//third_party/elixir:hex.lock.json")"#,
        ],
        set: "deps",
    },
    HubTag {
        ecosystem: Ecosystem::Julia,
        files: &[],
        locks: &[
            "third_party/julia/Manifest.toml",
            "third_party/julia/Manifest.bazel.json",
        ],
        manifests: &["third_party/julia/Project.toml"],
        module: [
            r#"pkg = use_extension("@rules_julia//julia/pkg:extensions.bzl", "pkg")"#,
            r#"pkg.from_manifest(name = "jl_deps", lockfile = "//third_party/julia:Manifest.bazel.json")"#,
        ],
        set: "jl_deps",
    },
    HubTag {
        ecosystem: Ecosystem::Nuget,
        files: &[],
        locks: &[
            "third_party/dotnet/nuget.lock.json",
            "third_party/dotnet/paket.lock",
        ],
        manifests: &["third_party/dotnet/paket.dependencies"],
        module: [
            r#"nuget = use_extension("//csharp:extensions.bzl", "nuget")"#,
            r#"nuget.lock(name = "nuget", lock = "//third_party/dotnet:nuget.lock.json")"#,
        ],
        set: "nuget",
    },
    HubTag {
        ecosystem: Ecosystem::PowerShell,
        files: &[],
        locks: &["ps/powershell.lock.json"],
        manifests: &["ps/PSGallery.requirements.psd1"],
        module: [
            r#"powershell = use_extension("@rules_dx//powershell:extensions.bzl", "powershell")"#,
            r#"powershell.lock(name = "gallery", lock = "//ps:powershell.lock.json")"#,
        ],
        set: "gallery",
    },
    HubTag {
        ecosystem: Ecosystem::Pub,
        files: &[],
        locks: &["third_party/dart/pubspec.lock"],
        manifests: &["third_party/dart/pubspec.yaml"],
        module: [
            r#"pub = use_extension("@rules_dart//dart/pub:extensions.bzl", "pub")"#,
            r#"pub.from_lock(name = "dart_deps", lock = "//third_party/dart:pubspec.lock")"#,
        ],
        set: "dart_deps",
    },
    HubTag {
        ecosystem: Ecosystem::Pub,
        files: &[],
        locks: &["third_party/dart/pubspec.lock"],
        manifests: &["third_party/dart/pubspec.yaml"],
        module: [
            r#"pub = use_extension("//dart:extensions.bzl", "pub", dev_dependency = True)"#,
            r#"pub.from_lock(name = "dx_dart_deps", lock = "//third_party/dart:pubspec.lock")"#,
        ],
        set: "dx_dart_deps",
    },
    HubTag {
        ecosystem: Ecosystem::Ruby,
        files: &[],
        locks: &["r/ruby.lock.json", "r/Gemfile.lock"],
        manifests: &["r/Gemfile"],
        module: [
            r#"ruby = use_extension("@rules_dx//ruby:extensions.bzl", "ruby")"#,
            r#"ruby.lock(name = "gems", lock = "//r:ruby.lock.json")"#,
        ],
        set: "gems",
    },
    HubTag {
        ecosystem: Ecosystem::SwiftPm,
        files: &[],
        locks: &["app/Package.resolved", "app/swiftpm.lock.json"],
        manifests: &["app/Package.swift"],
        module: [
            r#"swiftpm = use_extension("@rules_dx//swift:extensions.bzl", "swiftpm")"#,
            r#"swiftpm.lock(name = "swiftpm", lock = "//app:swiftpm.lock.json")"#,
        ],
        set: "swiftpm",
    },
    HubTag {
        ecosystem: Ecosystem::Zig,
        files: &[],
        locks: &["app/zig.lock.json"],
        manifests: &["app/build.zig.zon"],
        module: [
            r#"zig = use_extension("@rules_dx//zig:extensions.bzl", "zig")"#,
            r#"zig.lock(name = "zig_pkgs", lock = "//app:zig.lock.json")"#,
        ],
        set: "zig_pkgs",
    },
];

#[test]
fn a_hub_tag_becomes_the_set_beside_its_lock() {
    for tag in HUB_TAGS {
        let registry = found(&tag.module.join("\n"), tag.files);
        let [ref set] = *registry.sets.as_slice() else {
            panic!("{:?} makes {:?}", tag.module, registry.names());
        };
        assert_eq!(set.name, tag.set, "{:?}", tag.module);
        assert_eq!(set.ecosystem, tag.ecosystem, "{:?}", tag.module);
        assert_eq!(set.manifests, tag.manifests, "{:?}", tag.module);
        assert_eq!(set.locks, tag.locks, "{:?}", tag.module);
    }
}

#[test]
fn a_tagged_ecosystem_is_named_and_updated_on_the_command_line() {
    for (name, ecosystem) in [
        ("ansible", Ecosystem::Ansible),
        ("bicep", Ecosystem::Bicep),
        ("zig", Ecosystem::Zig),
    ] {
        assert_eq!(Ecosystem::parse(name), Some(ecosystem), "{name}");
        assert_eq!(ecosystem.supported_update(), "update", "{name}");
    }
}

#[test]
fn an_ansible_set_locks_in_one_json_file() {
    let set = |locks: &[&str]| ResolvedSet {
        dir: "play".to_owned(),
        ecosystem: Ecosystem::Ansible,
        locks: strings(locks),
        manifests: strings(&["play/requirements.yml"]),
        name: "cols".to_owned(),
        repository: None,
        unread: None,
    };
    check_ansible_layout(&set(&["play/ansible.lock.json"])).unwrap();
    assert_eq!(
        check_ansible_layout(&set(&["play/requirements.lock"])),
        Err(DependencySetsError::MissingPinnedLock {
            ecosystem: "ansible",
            name: "cols".to_owned(),
            path: "lock.json".to_owned(),
        })
    );
}

#[test]
fn julia_layout_needs_both_locks_to_name_the_same_versions() {
    let scratch = dx_test_scratch::tempdir("dx-julia-layout-");
    let dir = scratch.path().to_path_buf();
    let manifest = "manifest_format = \"2.1\"\n[[deps.Glob]]\nuuid = \"y\"\ngit-tree-sha1 = \"4df9f7e06108728ebf00a0a11edee4b29a482bb2\"\nversion = \"1.3.1\"\n[[deps.Dates]]\nuuid = \"x\"\nversion = \"1.11.0\"\n";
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
        unread: None,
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
