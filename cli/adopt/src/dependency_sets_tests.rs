use super::*;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs as unix_fs;
#[cfg(unix)]
use std::path::PathBuf;

type Spec<'src> = (&'src str, Ecosystem, &'src [&'src str], &'src [&'src str]);

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn try_registry(specs: &[Spec<'_>]) -> Result<Registry, DependencySetsError> {
    let mut sets = Vec::new();
    for spec in specs {
        sets.push(hub_set(spec.0, spec.1, strings(spec.2), strings(spec.3))?);
    }
    check_conflicts(&sets)?;
    sets.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(Registry { sets })
}

fn registry(specs: &[Spec<'_>]) -> Registry {
    try_registry(specs).expect("valid registry")
}

fn two_uv() -> Registry {
    registry(&[
        (
            "frontend",
            Ecosystem::Uv,
            &["apps/frontend/pyproject.toml"],
            &["apps/frontend/uv.lock"],
        ),
        (
            "worker",
            Ecosystem::Uv,
            &["services/worker/pyproject.toml"],
            &["services/worker/uv.lock"],
        ),
    ])
}

fn discovered(root: &str, files: &[(&str, &str)]) -> Result<Option<Registry>, DependencySetsError> {
    let files_next: BTreeMap<String, String> = files
        .iter()
        .map(|entry| (entry.0.to_owned(), entry.1.to_owned()))
        .collect();
    discover(root, &|rel: &str| {
        files_next
            .get(rel)
            .cloned()
            .ok_or_else(|| format!("{rel}: missing"))
    })
}

fn found(root: &str, files: &[(&str, &str)]) -> Registry {
    discovered(root, files)
        .expect("valid hubs")
        .expect("hubs present")
}

const CRATE_EXT: &str =
    "crate = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\n";
const MAVEN_EXT: &str =
    "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n";
const NPM_EXT: &str = "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n";
const UV_EXT: &str = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\n";

#[test]
fn cargo_hubs_become_sets_with_the_lock_dir_manifest_first() {
    let module = format!(
        "{CRATE_EXT}crate.from_cargo(name = \"dx_crates\", cargo_lockfile = \"//b:Cargo.lock\", lockfile = \"//:cargo-bazel-lock.json\", manifests = [\"//a:Cargo.toml\", \"//b:Cargo.toml\"])\ncrate.from_cargo(name = \"nolock\", manifests = [\"//c:Cargo.toml\"])\n"
    );
    let registry = found(&module, &[]);
    assert_eq!(registry.names(), vec!["dx_crates"]);
    let set = registry.find("dx_crates").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Cargo);
    assert_eq!(set.manifests, ["b/Cargo.toml", "a/Cargo.toml"]);
    assert_eq!(set.locks, ["b/Cargo.lock", "cargo-bazel-lock.json"]);
    assert_eq!(set.scopes, [".", "a", "b"]);
    assert_eq!(set.repository.as_deref(), Some("dx_crates"));
    assert_eq!(ResolvedSet::of(set).dir, "b");
}

#[test]
fn maven_installs_with_a_lock_file_become_sets() {
    let module = format!(
        "{MAVEN_EXT}maven.from_toml(libs_versions_toml = \"//third_party:libs.versions.toml\")\nmaven.install(lock_file = \"//third_party:maven_install.json\")\nmaven.install(name = \"tool\", artifacts = [\"a:b:1\"], lock_file = \"//tools:tool_install.json\")\nmaven.install(name = \"nolock\")\n"
    );
    let registry = found(&module, &[]);
    assert_eq!(registry.names(), vec!["maven", "tool"]);
    assert_eq!(
        registry.find("tool").expect("tool").manifests,
        [MODULE_BAZEL]
    );
    let set = registry.find("maven").expect("maven");
    assert_eq!(set.ecosystem, Ecosystem::Maven);
    assert_eq!(set.manifests, ["third_party/libs.versions.toml"]);
    assert_eq!(set.locks, ["third_party/maven_install.json"]);
    assert_eq!(set.scopes, ["third_party"]);
    assert_eq!(set.repository.as_deref(), Some("maven"));
}

#[test]
fn npm_translate_locks_become_sets() {
    let module = format!(
        "{NPM_EXT}npm.npm_translate_lock(name = \"web\", pnpm_lock = \"//apps/web:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"bare\")\n"
    );
    let registry = found(&module, &[]);
    assert_eq!(registry.names(), vec!["web"]);
    let set = registry.find("web").expect("web");
    assert_eq!(set.ecosystem, Ecosystem::Npm);
    assert_eq!(set.manifests, ["apps/web/package.json"]);
    assert_eq!(set.locks, ["apps/web/pnpm-lock.yaml"]);
    assert_eq!(set.repository, None);
}

#[test]
fn uv_projects_are_named_by_hub_and_directory() {
    let module = format!(
        "{UV_EXT}uv.project(hub_name = \"pypi\", lock = \"//apps/api:uv.lock\", pyproject = \"//apps/api:pyproject.toml\")\nuv.project(hub_name = \"pypi\", lock = \"//:uv.lock\", pyproject = \"//:pyproject.toml\")\n"
    );
    let registry = found(&module, &[]);
    assert_eq!(registry.names(), vec!["pypi", "pypi-api"]);
    let api = registry.find("pypi-api").expect("api");
    assert_eq!(api.ecosystem, Ecosystem::Uv);
    assert_eq!(api.manifests, ["apps/api/pyproject.toml"]);
    assert_eq!(api.locks, ["apps/api/uv.lock"]);
    assert_eq!(registry.find("pypi").expect("root").scopes, ["."]);
}

#[test]
fn go_deps_files_become_the_go_set() {
    let module = "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//third_party/go:go.mod\")\n";
    let registry = found(module, &[]);
    let set = registry.find("go").expect("go");
    assert_eq!(set.ecosystem, Ecosystem::Go);
    assert_eq!(set.manifests, ["third_party/go/go.mod"]);
    assert_eq!(set.locks, ["third_party/go/go.sum"]);
}

#[test]
fn opam_packages_become_opam_sets() {
    let module = "opam = use_extension(\"//ocaml:extensions.bzl\", \"opam\")\nopam.lock(name = \"app_opam\", lock = \"//ocaml/app:opam.lock.json\")\n";
    let lock = r#"{"ecosystem": "opam", "inputs": {"app.opam": "00", "app.opam.locked": "11"}, "packages": []}"#;
    let registry = found(module, &[("ocaml/app/opam.lock.json", lock)]);
    let set = registry.find("app_opam").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Opam);
    assert_eq!(set.manifests, ["ocaml/app/app.opam"]);
    assert_eq!(
        set.locks,
        ["ocaml/app/app.opam.locked", "ocaml/app/opam.lock.json"]
    );
    check_opam_layout(&ResolvedSet::of(set)).unwrap();
}

#[test]
fn haskell_packages_become_cabal_sets() {
    let module = "cabal = use_extension(\"//haskell:extensions.bzl\", \"cabal\")\ncabal.lock(name = \"hackage\", lock = \"//third_party:cabal.lock.json\")\n";
    let registry = found(module, &[]);
    let set = registry.find("hackage").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Cabal);
    assert_eq!(set.manifests, ["third_party/cabal.project"]);
    assert_eq!(
        set.locks,
        [
            "third_party/cabal.project.freeze",
            "third_party/cabal.lock.json"
        ]
    );
}

#[test]
fn a_stack_lock_beside_cabal_project_joins_the_cabal_set() {
    let module = "cabal = use_extension(\"//haskell:extensions.bzl\", \"cabal\")\ncabal.lock(name = \"hackage\", lock = \"//hs:cabal.lock.json\")\n";
    let registry = found(module, &[("hs/stack.yaml.lock", "packages: []\n")]);
    let set = registry.find("hackage").expect("set");
    assert_eq!(
        set.locks,
        [
            "hs/cabal.project.freeze",
            "hs/cabal.lock.json",
            "hs/stack.yaml.lock"
        ]
    );
}

#[test]
fn cabal_layout_compares_freeze_and_sidecar_versions() {
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-cabal-").unwrap();
    let root = scratch.path();
    fs::create_dir_all(root.join("hs")).expect("dir");
    fs::write(
        root.join("hs/cabal.project.freeze"),
        "constraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n",
    )
    .expect("freeze");
    let sidecar = |safe: &str| {
        format!(
            "{{\"packages\":[{{\"name\":\"base\",\"version\":\"4.20.2.0\"}},{{\"name\":\"safe\",\"version\":\"{safe}\"}}]}}"
        )
    };
    let set = ResolvedSet {
        dir: "hs".to_owned(),
        ecosystem: Ecosystem::Cabal,
        locks: vec![
            "hs/cabal.project.freeze".to_owned(),
            "hs/cabal.lock.json".to_owned(),
        ],
        manifests: vec!["hs/cabal.project".to_owned()],
        name: "hackage".to_owned(),
        repository: None,
    };
    fs::write(root.join("hs/cabal.lock.json"), sidecar("0.3.21")).expect("sidecar");
    check_cabal_layout(root, &set).unwrap();
    fs::write(root.join("hs/cabal.lock.json"), sidecar("0.3.20")).expect("sidecar");
    let message = check_cabal_layout(root, &set)
        .expect_err("stale")
        .to_string();
    assert!(message.contains("safe 0.3.20"), "{message}");
}

fn cpan_registry() -> &'static dx_families::Hub {
    dx_families::hub("cpan").expect("setup.hubs entry cpan")
}

fn cpan_paths(dir: &str) -> (String, [String; 2]) {
    let hub = cpan_registry();
    let state = hub.state.as_ref().expect("cpan state");
    let lock = hub.lock.as_ref().expect("cpan lock");
    (
        format!("{dir}/{}", hub.manifest),
        [format!("{dir}/{state}"), format!("{dir}/{lock}")],
    )
}

#[test]
fn cpan_installs_become_cpan_sets() {
    let hub = cpan_registry();
    let tag = hub.tag.as_ref().expect("cpan tag");
    let lock = hub.lock.as_ref().expect("cpan lock");
    let module = format!(
        "cpan = use_extension(\"{}\", \"{}\")\ncpan.{tag}(name = \"perl_cpan\", lock = \"//perl/private/tools:{lock}\")\n",
        hub.extension, hub.ecosystem
    );
    let registry = discover(&module, &|_: &str| Err("none".to_owned()))
        .expect("discovers")
        .expect("registry");
    let set = registry.find("perl_cpan").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Cpan);
    let (manifest, locks) = cpan_paths("perl/private/tools");
    assert_eq!(set.manifests, [manifest]);
    assert_eq!(set.locks, locks);
}

const CPAN_SNAPSHOT: &str = "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Try-Tiny-0.31\n    pathname: E/ET/ETHER/Try-Tiny-0.31.tar.gz\n";

fn cpan_workspace(lock: &str) -> (dx_test_scratch::TempDir, ResolvedSet) {
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-cpan-").unwrap();
    let root = scratch.path();
    fs::create_dir_all(root.join("perl")).expect("dir");
    let (manifest, [state_path, lock_path]) = cpan_paths("perl");
    fs::write(root.join(&state_path), CPAN_SNAPSHOT).expect("snapshot");
    fs::write(root.join(&lock_path), lock).expect("lock");
    let set = ResolvedSet {
        dir: "perl".to_owned(),
        ecosystem: Ecosystem::Cpan,
        locks: vec![state_path, lock_path],
        manifests: vec![manifest],
        name: "perl_cpan".to_owned(),
        repository: None,
    };
    (scratch, set)
}

#[test]
fn cpan_layout_accepts_a_lock_that_matches_the_snapshot() {
    let (scratch, set) = cpan_workspace(
        "{\"packages\":[{\"name\":\"Try-Tiny\",\"archives\":[{\"strip_prefix\":\"Try-Tiny-0.31\"}]}]}",
    );
    assert_eq!(check_backend_settings(scratch.path(), &set), Ok(()));
}

#[test]
fn cpan_layout_rejects_a_stale_lock_json() {
    let (scratch, set) = cpan_workspace(
        "{\"packages\":[{\"name\":\"Try-Tiny\",\"archives\":[{\"strip_prefix\":\"Try-Tiny-0.30\"}]}]}",
    );
    let error = check_backend_settings(scratch.path(), &set).expect_err("stale");
    let message = error.to_string();
    assert!(message.contains("Try-Tiny-0.31"), "{message}");
    assert!(message.contains("run the cpan lock step"), "{message}");
}

#[test]
fn composer_locks_become_composer_sets() {
    let module = "composer = use_extension(\"@rules_dx//php:extensions.bzl\", \"composer\")\ncomposer.lock(name = \"vendor\", lock = \"//php:composer.lock.json\")\n";
    let registry = discover(module, &|_: &str| Err("none".to_owned()))
        .expect("discovers")
        .expect("registry");
    let set = registry.find("vendor").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Composer);
    assert_eq!(set.manifests, ["php/composer.json"]);
    assert_eq!(set.locks, ["php/composer.lock.json", "php/composer.lock"]);
}

#[test]
fn dub_locks_become_dub_sets() {
    let module = "dub = use_extension(\"@rules_dx//d:extensions.bzl\", \"dub\")\ndub.lock(name = \"dub_deps\", lock = \"//d:dub.lock.json\")\n";
    let read = |path: &str| match path {
        "d/dub.sdl" => Ok(String::new()),
        _ => Err("none".to_owned()),
    };
    let registry = discover(module, &read)
        .expect("discovers")
        .expect("registry");
    let set = registry.find("dub_deps").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Dub);
    assert_eq!(set.manifests, ["d/dub.sdl"]);
    assert_eq!(set.locks, ["d/dub.lock.json", "d/dub.selections.json"]);
}

#[test]
fn fpm_locks_become_fpm_sets() {
    let module = "fpm = use_extension(\"@rules_dx//fortran:extensions.bzl\", \"fpm\")\nfpm.lock(name = \"fpm_deps\", lock = \"//f:fpm.lock.json\")\n";
    let read = |_: &str| Err("none".to_owned());
    let registry = discover(module, &read)
        .expect("discovers")
        .expect("registry");
    let set = registry.find("fpm_deps").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Fpm);
    assert_eq!(set.manifests, ["f/fpm.toml"]);
    assert_eq!(set.locks, ["f/fpm.lock.json"]);
}

#[test]
fn luarocks_locks_become_luarocks_sets() {
    let module = "luarocks = use_extension(\"@rules_dx//lua:extensions.bzl\", \"luarocks\")\nluarocks.lock(name = \"rocks\", lock = \"//lua:luarocks.lock.json\")\n";
    let registry = found(module, &[]);
    let set = registry.find("rocks").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::LuaRocks);
    assert_eq!(set.manifests, ["lua/*.rockspec"]);
    assert_eq!(set.locks, ["lua/luarocks.lock.json"]);
    check_backend_settings(Path::new("."), &ResolvedSet::of(set)).unwrap();
    assert_eq!(Ecosystem::parse("luarocks"), Some(Ecosystem::LuaRocks));
    assert_eq!(Ecosystem::LuaRocks.advisory_family(), None);
    assert_eq!(Ecosystem::LuaRocks.supported_update(), "update");
    validate_package(Ecosystem::LuaRocks, "lua-cjson").unwrap();
}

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
    let scratch = dx_test_scratch::scratch("dx-julia-layout-").unwrap();
    let dir = scratch.path().to_path_buf();
    let manifest = "manifest_format = \"2.0\"\n[[deps.Glob]]\nversion = \"1.3.1\"\n[[deps.Dates]]\nuuid = \"x\"\n";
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
    assert_eq!(set.locks, ["third_party/elixir/hex.lock.json"]);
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

#[test]
fn included_module_files_are_followed() {
    let module = "include(\"//tools:deps.MODULE.bazel\")\n";
    let included = format!(
        "{NPM_EXT}npm.npm_translate_lock(name = \"tools\", pnpm_lock = \"//tools:pnpm-lock.yaml\")\n"
    );
    let registry = found(module, &[("tools/deps.MODULE.bazel", &included)]);
    assert_eq!(registry.names(), vec!["tools"]);
}

#[test]
fn a_module_without_hubs_is_not_a_registry() {
    assert_eq!(discovered("module(name = \"x\")\n", &[]), Ok(None));
}

#[test]
fn hub_problems_fail_closed() {
    let duplicate = format!(
        "{UV_EXT}uv.project(hub_name = \"pypi\", lock = \"//a/api:uv.lock\", pyproject = \"//a/api:pyproject.toml\")\nuv.project(hub_name = \"pypi\", lock = \"//b/api:uv.lock\", pyproject = \"//b/api:pyproject.toml\")\n"
    );
    assert_eq!(
        discovered(&duplicate, &[]),
        Err(DependencySetsError::DuplicateName {
            name: "pypi-api".to_owned()
        })
    );
    let shared = format!(
        "{NPM_EXT}npm.npm_translate_lock(name = \"a\", pnpm_lock = \"//:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"b\", pnpm_lock = \"//:pnpm-lock.yaml\")\n"
    );
    assert!(matches!(
        discovered(&shared, &[]),
        Err(DependencySetsError::ConflictingOwnership {
            names: _names,
            path: _path
        })
    ));
    let computed = format!("{NPM_EXT}npm.npm_translate_lock(name = NAME)\n");
    assert!(matches!(
        discovered(&computed, &[]),
        Err(DependencySetsError::Module { detail: _detail })
    ));
    assert!(matches!(
        discovered(
            "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\")\n",
            &[]
        ),
        Err(DependencySetsError::Module { detail: _detail })
    ));
}

#[test]
fn load_reads_the_workspace_module() {
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-absent-").unwrap();
    assert_eq!(load(&scratch.path().join("absent")).expect("absent"), None);
    fs::write(
        scratch.path().join(MODULE_BAZEL),
        "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//:go.mod\")\n",
    )
    .expect("module");
    let registry = load(scratch.path()).expect("loads").expect("registry");
    assert_eq!(registry.names(), vec!["go"]);
}

#[test]
fn names_and_repositories_must_be_plain() {
    for bad in ["", "a:b", "_a", "a b", "@a"] {
        assert_eq!(
            hub_set(
                bad,
                Ecosystem::Uv,
                strings(&["a/pyproject.toml"]),
                strings(&["a/uv.lock"])
            ),
            Err(DependencySetsError::InvalidName {
                name: bad.to_owned()
            }),
            "{bad}"
        );
    }
    assert_eq!(
        hub_set(
            "1crates",
            Ecosystem::Cargo,
            strings(&["a/Cargo.toml"]),
            strings(&["a/Cargo.lock"])
        ),
        Err(DependencySetsError::InvalidRepository {
            name: "1crates".to_owned(),
            repository: "1crates".to_owned(),
        })
    );
    let _ok_a = hub_set(
        "Crate_index.v2-x",
        Ecosystem::Cargo,
        strings(&["a/Cargo.toml"]),
        strings(&["a/Cargo.lock"]),
    )
    .unwrap();
    for bad in [
        "../up/pyproject.toml",
        "a/../../pyproject.toml",
        "/abs/pyproject.toml",
    ] {
        assert!(
            matches!(
                hub_set("a", Ecosystem::Uv, strings(&[bad]), strings(&["a/uv.lock"])),
                Err(DependencySetsError::EscapingPath {
                    name: _name,
                    path: _path
                })
            ),
            "{bad}"
        );
    }
}

#[test]
fn two_same_ecosystem_sets_sort_by_name() {
    let registry = two_uv();
    assert_eq!(registry.names(), vec!["frontend", "worker"]);
    let frontend = registry.find("frontend").expect("frontend");
    assert_eq!(frontend.ecosystem, Ecosystem::Uv);
    assert_eq!(frontend.manifests, vec!["apps/frontend/pyproject.toml"]);
    assert_eq!(frontend.locks, vec!["apps/frontend/uv.lock"]);
    assert_eq!(frontend.scopes, vec!["apps/frontend"]);
    assert_eq!(ResolvedSet::of(frontend).dir, "apps/frontend");
}

#[test]
fn bare_selection_resolves_every_configured_set_full() {
    let registry = two_uv();
    let resolved = resolve(&registry, &[]).expect("bare");
    assert_eq!(resolved.len(), 2);
    assert_eq!(resolved[0].set.name, "frontend");
    assert_eq!(resolved[0].request, Selection::Full);
    assert_eq!(resolved[1].set.name, "worker");
    assert_eq!(resolved[1].request, Selection::Full);
}
#[test]
fn names_scopes_and_packages_resolve() {
    let registry = two_uv();
    let resolved = resolve(&registry, &strings(&["frontend"])).expect("name");
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].set.name, "frontend");
    let resolved_2 = resolve(&registry, &strings(&["apps/frontend/app"])).expect("nested scope");
    assert_eq!(resolved_2.len(), 1);
    assert_eq!(resolved_2[0].set.name, "frontend");
    let resolved_3 =
        resolve(&registry, &strings(&["//services/worker:target"])).expect("label scope");
    assert_eq!(resolved_3.len(), 1);
    assert_eq!(resolved_3[0].set.name, "worker");
    let resolved_4 = resolve(&registry, &strings(&["//..."])).expect("repo scope");
    assert_eq!(resolved_4.len(), 2);
    let resolved_5 =
        resolve(&registry, &strings(&["frontend:anyio", "frontend:httpx"])).expect("packages");
    assert_eq!(resolved_5.len(), 1);
    assert_eq!(
        resolved_5[0].request,
        Selection::Packages(vec!["anyio".to_owned(), "httpx".to_owned()])
    );
    let resolved_6 =
        resolve(&registry, &strings(&["frontend", "frontend:httpx"])).expect("full wins");
    assert_eq!(resolved_6[0].request, Selection::Full);
}

#[test]
fn unknown_selectors_and_scopes_fail_closed() {
    let registry = two_uv();
    assert!(matches!(
        resolve(&registry, &strings(&["cargo"])),
        Err(DependencySetsError::UnknownSelector {
            names: _names,
            selector: _selector
        })
    ));
    assert!(matches!(
        resolve(&registry, &strings(&["docs/cli/README.md"])),
        Err(DependencySetsError::NoOwningSet {
            names: _names,
            scope: _scope
        })
    ));
    assert!(matches!(
        resolve(&registry, &strings(&["frontend:"])),
        Err(DependencySetsError::InvalidPackage {
            package: _package,
            reason: _reason,
            set: _set
        })
    ));
    assert!(matches!(
        resolve(&registry, &strings(&["frontend:bad name"])),
        Err(DependencySetsError::InvalidPackage {
            package: _package,
            reason: _reason,
            set: _set
        })
    ));
}

#[test]
fn root_scope_owns_only_root_package_labels() {
    let specs = |root: &'static [&'static str], lock: &'static [&'static str]| {
        registry(&[
            ("root", Ecosystem::Npm, root, lock),
            (
                "leaf",
                Ecosystem::Uv,
                &["apps/leaf/pyproject.toml"],
                &["apps/leaf/uv.lock"],
            ),
        ])
    };
    let registry = specs(&["package.json"], &["pnpm-lock.yaml"]);
    for target in ["//:node_modules", "//:", "."] {
        assert_eq!(owning_sets(&registry, target), vec!["root"], "{target}");
    }
    assert_eq!(owning_sets(&registry, "//foo:bar"), Vec::<&str>::new());
    assert_eq!(owning_sets(&registry, "//apps/leaf:t"), vec!["leaf"]);
    assert_eq!(owning_sets(&registry, "//foo/..."), Vec::<&str>::new());
    assert_eq!(owning_sets(&registry, "//...").len(), 2);
    assert_eq!(owning_sets(&registry, "//:MODULE.bazel").len(), 2);
    let bare = specs(&["apps/root/package.json"], &["apps/root/pnpm-lock.yaml"]);
    assert_eq!(owning_sets(&bare, "//:x"), Vec::<&str>::new());
}

#[test]
fn declared_manifests_and_locks_select_their_own_set() {
    let registry = registry(&[
        (
            "cargo",
            Ecosystem::Cargo,
            &["rust/Cargo.toml"],
            &["rust/Cargo.lock", "cargo-bazel-lock.json"],
        ),
        (
            "maven",
            Ecosystem::Maven,
            &["third_party/jvm/libs.versions.toml"],
            &["third_party/jvm/maven_install.json"],
        ),
        (
            "npm",
            Ecosystem::Npm,
            &["web/package.json"],
            &["web/pnpm-lock.yaml"],
        ),
        ("root", Ecosystem::Uv, &["pyproject.toml"], &["uv.lock"]),
    ]);
    assert_eq!(
        owning_sets(&registry, "//:cargo-bazel-lock.json"),
        vec!["cargo"]
    );
    assert_eq!(
        owning_sets(&registry, "third_party/jvm/maven_install.json"),
        vec!["maven"]
    );
    assert_eq!(
        owning_sets(&registry, "//third_party/jvm:maven_install.json"),
        vec!["maven"]
    );
    assert_eq!(owning_sets(&registry, "//web:pnpm-lock.yaml"), vec!["npm"]);
    assert_eq!(owning_sets(&registry, "//:other"), vec!["cargo", "root"]);
}

#[test]
fn overlapping_scopes_resolve_to_every_owner() {
    let registry = registry(&[
        (
            "mono",
            Ecosystem::Uv,
            &["apps/pyproject.toml"],
            &["apps/uv.lock"],
        ),
        (
            "leaf",
            Ecosystem::Uv,
            &["apps/leaf/pyproject.toml"],
            &["apps/leaf/uv.lock"],
        ),
    ]);
    let resolved = resolve(&registry, &strings(&["apps/leaf/app"])).expect("overlap");
    assert_eq!(resolved.len(), 2);
    let resolved_7 = resolve(&registry, &strings(&["//apps/..."])).expect("recursive");
    assert_eq!(resolved_7.len(), 2);
}

fn settings_workspace(
    name: &str,
    pyproject: &str,
    config: Option<&str>,
) -> dx_test_scratch::TempDir {
    let scratch =
        dx_test_scratch::scratch(&format!("dx-dependency-sets-settings-{name}-")).unwrap();
    let workspace = scratch.path().to_path_buf();
    fs::create_dir_all(workspace.join("apps/frontend")).expect("mkdir");
    fs::write(workspace.join("apps/frontend/pyproject.toml"), pyproject).expect("pyproject");
    if let Some(config_next) = config {
        fs::write(
            workspace.join(config_next),
            "exclude-newer = \"2020-01-01T00:00:00Z\"\n",
        )
        .expect("uv.toml");
    }
    scratch
}

#[test]
fn uv_settings_allow_project_metadata_only() {
    let registry = two_uv();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    let metadata = "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n\n[tool.uv]\npackage = false\ndev-dependencies = []\n\n[tool.uv.sources]\nlocal = { path = \"../local\" }\n\n[tool.ruff]\nline-length = 100\n";
    let scratch = settings_workspace("ok", metadata, None);
    let workspace = scratch.path().to_path_buf();
    assert_eq!(check_backend_settings(&workspace, &frontend), Ok(()));
    let resolver = "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n\n[tool.uv]\nexclude-newer = \"2020-01-01T00:00:00Z\"\nindex-url = \"https://example.invalid/simple\"\n";
    let scratch_2 = settings_workspace("tool", resolver, None);
    let workspace_2 = scratch_2.path().to_path_buf();
    let error = check_backend_settings(&workspace_2, &frontend).expect_err("resolver settings");
    assert_eq!(
        error,
        DependencySetsError::UnsupportedSettings {
            detail: "apps/frontend/pyproject.toml sets [tool.uv] exclude-newer, index-url"
                .to_owned(),
            name: "frontend".to_owned(),
        }
    );
    let message = error.to_string();
    assert!(message.contains("\"frontend\""), "{message}");
    assert!(message.contains("does not apply"), "{message}");
}

#[test]
fn uv_config_files_in_the_set_or_its_parents_are_unsupported() {
    let registry = two_uv();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    let plain = "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n";
    for (config, shown) in [
        ("apps/frontend/uv.toml", "apps/frontend/uv.toml exists"),
        ("apps/uv.toml", "apps/uv.toml exists"),
        ("uv.toml", "uv.toml exists"),
    ] {
        let scratch = settings_workspace(&config.replace('/', "-"), plain, Some(config));
        let workspace = scratch.path().to_path_buf();
        assert_eq!(
            check_backend_settings(&workspace, &frontend),
            Err(DependencySetsError::UnsupportedSettings {
                detail: shown.to_owned(),
                name: "frontend".to_owned(),
            }),
            "{config}"
        );
    }
    let scratch = settings_workspace("missing", plain, None);
    let workspace = scratch.path().to_path_buf();
    fs::remove_file(workspace.join("apps/frontend/pyproject.toml")).expect("rm");
    assert!(matches!(
        check_backend_settings(&workspace, &frontend),
        Err(DependencySetsError::Read {
            detail: _detail,
            rel: _rel
        })
    ));
}

#[test]
fn parent_uv_workspaces_are_unsupported() {
    let registry = two_uv();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    let plain = "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n";
    for (parent, shown) in [
        (
            "apps/pyproject.toml",
            "apps/pyproject.toml sets [tool.uv.workspace]",
        ),
        ("pyproject.toml", "pyproject.toml sets [tool.uv.workspace]"),
    ] {
        let scratch = settings_workspace(&parent.replace('/', "-"), plain, None);
        let workspace = scratch.path().to_path_buf();
        fs::write(
            workspace.join(parent),
            "[tool.uv.workspace]\nmembers = [\"frontend\"]\n",
        )
        .expect("parent pyproject");
        assert_eq!(
            check_backend_settings(&workspace, &frontend),
            Err(DependencySetsError::UnsupportedSettings {
                detail: shown.to_owned(),
                name: "frontend".to_owned(),
            }),
            "{parent}"
        );
    }
    let scratch = settings_workspace("plain-parent", plain, None);
    let workspace = scratch.path().to_path_buf();
    fs::write(workspace.join("pyproject.toml"), plain).expect("parent pyproject");
    assert_eq!(check_backend_settings(&workspace, &frontend), Ok(()));
}

#[test]
fn missing_files_fail_closed_with_paths() {
    let registry = two_uv();
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-missing-").unwrap();
    let workspace = scratch.path().join("absent");
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    assert!(matches!(
        check_files(&workspace, &frontend, true),
        Err(DependencySetsError::MissingFile {
            name: _name,
            path: _path,
            rel: _rel
        })
    ));
}

#[cfg(unix)]
mod link_confinement {
    use super::*;

    fn setup() -> (dx_test_scratch::TempDir, PathBuf, ResolvedSet) {
        let outer = dx_test_scratch::scratch("dx-linkconf-").unwrap();
        let workspace = outer.path().join("ws");
        fs::create_dir_all(&workspace).expect("ws");
        let registry = two_uv();
        let set = ResolvedSet::of(registry.find("frontend").expect("frontend"));
        (outer, workspace, set)
    }

    fn link_out(outer: &Path, workspace: &Path, rel: &str) -> PathBuf {
        let outside = outer.join("outside.txt");
        fs::write(&outside, "x").expect("outside");
        let at = workspace.join(rel);
        fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
        unix_fs::symlink(&outside, at).expect("link");
        outside
    }

    fn is_outside(result: &Result<(), DependencySetsError>) -> bool {
        matches!(
            result,
            Err(DependencySetsError::OutsideWorkspace {
                name: _name,
                path: _path,
                rel: _rel
            })
        )
    }

    #[test]
    fn manifest_linking_outside_is_rejected() {
        let (outer, workspace, set) = setup();
        let _output_2 = link_out(outer.path(), &workspace, &set.manifests[0]);
        assert!(is_outside(&check_files(&workspace, &set, false)));
    }

    #[test]
    fn lock_linking_outside_is_rejected_with_and_without_need_lock() {
        let (outer, workspace, set) = setup();
        for manifest in &set.manifests {
            let at = workspace.join(manifest);
            fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
            fs::write(at, "").expect("manifest");
        }
        let _output = link_out(outer.path(), &workspace, &set.locks[0]);
        assert!(is_outside(&check_files(&workspace, &set, false)));
        assert!(is_outside(&check_files(&workspace, &set, true)));
    }

    #[test]
    fn dangling_lock_link_is_rejected_without_need_lock() {
        let (outer, workspace, set) = setup();
        for manifest in &set.manifests {
            let at = workspace.join(manifest);
            fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
            fs::write(at, "").expect("manifest");
        }
        let at = workspace.join(&set.locks[0]);
        fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
        unix_fs::symlink(outer.path().join("nope"), at).expect("link");
        assert!(is_outside(&check_files(&workspace, &set, false)));
    }

    #[test]
    fn lock_linking_inside_is_accepted() {
        let (_outer, workspace, set) = setup();
        for manifest in &set.manifests {
            let at = workspace.join(manifest);
            fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
            fs::write(at, "").expect("manifest");
        }
        let real = workspace.join("real.lock");
        fs::write(&real, "x").expect("real");
        let at = workspace.join(&set.locks[0]);
        fs::create_dir_all(at.parent().expect("parent")).expect("dirs");
        unix_fs::symlink(&real, at).expect("link");
        assert_eq!(check_files(&workspace, &set, true), Ok(()));
    }
}

fn two_npm() -> Registry {
    registry(&[
        (
            "frontend",
            Ecosystem::Npm,
            &["apps/web/package.json"],
            &["apps/web/pnpm-lock.yaml"],
        ),
        (
            "worker",
            Ecosystem::Npm,
            &["services/worker/package.json"],
            &["services/worker/pnpm-lock.yaml"],
        ),
    ])
}

#[test]
fn npm_sets_load_under_their_own_names() {
    let registry = two_npm();
    assert_eq!(registry.names(), vec!["frontend", "worker"]);
    let frontend = registry.find("frontend").expect("frontend");
    assert_eq!(frontend.ecosystem, Ecosystem::Npm);
    assert_eq!(frontend.manifests, vec!["apps/web/package.json"]);
    assert_eq!(frontend.locks, vec!["apps/web/pnpm-lock.yaml"]);
    assert_eq!(ResolvedSet::of(frontend).dir, "apps/web");
    assert_eq!(Ecosystem::parse("npm"), Some(Ecosystem::Npm));
    assert_eq!(Ecosystem::Npm.name(), "npm");
    assert_eq!(Ecosystem::Npm.supported_check(), "check");
    assert_eq!(Ecosystem::Npm.supported_update(), "update");
    assert_eq!(Ecosystem::Npm.supported_audit(), "audit");
    for name in SUPPORTED_ECOSYSTEMS.split(", ") {
        assert!(Ecosystem::parse(name).is_some(), "{name}");
    }
    assert!(SUPPORTED_ECOSYSTEMS.split(", ").any(|name| name == "npm"));
}

#[test]
fn advisory_families_follow_the_ecosystem_never_the_set_name() {
    assert_eq!(Ecosystem::Uv.advisory_family(), Some("pypi"));
    assert_eq!(Ecosystem::Npm.advisory_family(), Some("npm"));
    assert_eq!(Ecosystem::Bazel.advisory_family(), None);
    assert_eq!(Ecosystem::Ruby.advisory_family(), Some("rubygems"));
    assert_eq!(Ecosystem::PowerShell.advisory_family(), None);
    let registry = two_npm();
    for set in &registry.sets {
        assert_eq!(set.ecosystem.advisory_family(), Some("npm"), "{}", set.name);
    }
}

#[test]
fn manifests_must_carry_the_ecosystem_file_name() {
    for (ecosystem, manifest, want) in [
        ("uv", "a/package.json", "pyproject.toml"),
        ("uv", "a/pyproject.toml.bak", "pyproject.toml"),
        ("npm", "a/pyproject.toml", "package.json"),
        ("npm", "a/package.json5", "package.json"),
        ("npm", "package.yaml", "package.json"),
        ("bazel", "a/package.json", "MODULE.bazel"),
        ("ruby", "a/gems.rb", "Gemfile"),
        ("ruby", "a/Gemfile.lock", "Gemfile"),
        ("cargo", "a/cargo.toml", "Cargo.toml"),
        ("cargo", "a/Cargo.lock", "Cargo.toml"),
        (
            "powershell",
            "a/requirements.psd1",
            "PSGallery.requirements.psd1",
        ),
    ] {
        let kind = Ecosystem::parse(ecosystem).expect("known");
        let error = hub_set("a", kind, strings(&[manifest]), strings(&["a/lock"]))
            .expect_err("wrong manifest name");
        assert_eq!(
            error,
            DependencySetsError::InvalidManifest {
                ecosystem: Ecosystem::parse(ecosystem).expect("known").name(),
                name: "a".to_owned(),
                path: manifest.to_owned(),
                want,
            },
            "{ecosystem} {manifest}"
        );
        assert!(error.to_string().contains(want), "{error}");
    }
    let _ok_a = hub_set(
        "root",
        Ecosystem::Npm,
        strings(&["package.json"]),
        strings(&["pnpm-lock.yaml"]),
    )
    .unwrap();
}

#[test]
fn npm_packages_allow_one_scope_and_lowercase_names() {
    let registry = two_npm();
    for package in [
        "react",
        "@types/node",
        "lodash.merge",
        "a-b_c",
        "@scope/x.y",
    ] {
        let resolved = resolve(&registry, &[format!("frontend:{package}")])
            .unwrap_or_else(|error| panic!("{package}: {error}"));
        assert_eq!(
            resolved,
            vec![ResolvedTarget {
                request: Selection::Packages(vec![package.to_owned()]),
                set: ResolvedSet::of(registry.find("frontend").expect("frontend")),
            }]
        );
    }
    for package in [
        "React",
        "@types",
        "@/node",
        "@types/",
        "@a/b/c",
        ".hidden",
        "_private",
        "a b",
        "a;rm",
        "--registry=x",
        "pkg@1.0.0",
    ] {
        assert!(
            matches!(
                resolve(&registry, &[format!("frontend:{package}")]),
                Err(DependencySetsError::InvalidPackage {
                    package: _package,
                    reason: _reason,
                    set: _set
                })
            ),
            "{package} must be rejected"
        );
    }
}

fn npm_workspace(name: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::scratch(&format!("dx-dependency-sets-npm-{name}-")).unwrap();
    let workspace = scratch.path().to_path_buf();
    fs::create_dir_all(workspace.join("apps/web")).expect("set dir");
    fs::write(workspace.join("apps/web/package.json"), "{}\n").expect("manifest");
    scratch
}

#[test]
fn npm_sets_need_their_own_pnpm_lock_and_no_parent_pnpm_workspace() {
    let registry = two_npm();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    let scratch = npm_workspace("plain");
    let workspace = scratch.path().to_path_buf();
    assert_eq!(check_backend_settings(&workspace, &frontend), Ok(()));
    fs::write(
        workspace.join("apps/web/pnpm-workspace.yaml"),
        "packages: []\n",
    )
    .expect("own workspace");
    assert_eq!(check_backend_settings(&workspace, &frontend), Ok(()));
    for parent in ["apps/pnpm-workspace.yaml", "pnpm-workspace.yaml"] {
        let scratch_3 = npm_workspace(&parent.replace('/', "-"));
        let workspace_3 = scratch_3.path().to_path_buf();
        fs::write(workspace_3.join(parent), "packages: [\"apps/*\"]\n").expect("parent workspace");
        assert_eq!(
            check_backend_settings(&workspace_3, &frontend),
            Err(DependencySetsError::UnsupportedNpmLayout {
                detail: format!("{parent} makes pnpm write the parent workspace lock"),
                dir: "apps/web".to_owned(),
                name: "frontend".to_owned(),
            }),
            "{parent}"
        );
    }
    let scratch_4 = npm_workspace("root-only");
    let workspace_4 = scratch_4.path().to_path_buf();
    fs::write(
        workspace_4.join("pnpm-workspace.yaml"),
        "packages:\n  - \".\" # root\nallowBuilds: {}\n",
    )
    .expect("root-only workspace");
    assert_eq!(check_backend_settings(&workspace_4, &frontend), Ok(()));
    assert!(npm_ignore_workspace(&workspace_4, &frontend).expect("hub"));
    fs::write(
        workspace_4.join("apps/web/pnpm-workspace.yaml"),
        "packages: []\n",
    )
    .expect("own workspace");
    assert!(!npm_ignore_workspace(&workspace_4, &frontend).expect("hub"));
    let scratch_5 = npm_workspace("members");
    let workspace_5 = scratch_5.path().to_path_buf();
    fs::write(
        workspace_5.join("pnpm-workspace.yaml"),
        "packages: [\"apps/*\"]\n",
    )
    .expect("members workspace");
    assert!(!npm_ignore_workspace(&workspace_5, &frontend).expect("hub"));
    let scratch_6 = npm_workspace("other-lock");
    let workspace_6 = scratch_6.path().to_path_buf();
    let mut other = frontend;
    other.locks = vec!["apps/web/bun.lockb".to_owned()];
    assert_eq!(
        check_backend_settings(&workspace_6, &other),
        Err(DependencySetsError::UnsupportedNpmLayout {
            detail: "locks must include apps/web/pnpm-lock.yaml, apps/web/yarn.lock, or apps/web/package-lock.json"
                .to_owned(),
            dir: "apps/web".to_owned(),
            name: "frontend".to_owned(),
        })
    );
    for (lock, backend) in [
        ("apps/web/yarn.lock", NpmBackend::Yarn),
        ("apps/web/package-lock.json", NpmBackend::Npm),
    ] {
        other.locks = vec![lock.to_owned()];
        assert_eq!(
            check_backend_settings(&workspace_6, &other),
            Ok(()),
            "{lock}"
        );
        assert_eq!(npm_backend(&other).expect("hub"), Some(backend));
    }
}

fn pinned() -> Registry {
    registry(&[
        (
            "gems",
            Ecosystem::Ruby,
            &["apps/rb/Gemfile"],
            &["apps/rb/ruby.lock.json", "apps/rb/Gemfile.lock"],
        ),
        (
            "modules",
            Ecosystem::PowerShell,
            &["tools/ps/PSGallery.requirements.psd1"],
            &["tools/ps/powershell.lock.json"],
        ),
    ])
}

#[test]
fn cpan_module_names_allow_double_colons() {
    for good in ["Moo", "Text::CSV", "Text::CSV_XS"] {
        validate_package(Ecosystem::Cpan, good).expect(good);
    }
    for bad in ["Text::", "::CSV", "Text:CSV", "Text::CSV-XS", ""] {
        assert!(validate_package(Ecosystem::Cpan, bad).is_err(), "{bad}");
    }
}

#[test]
fn ruby_and_powershell_sets_load_as_ecosystems() {
    let registry = pinned();
    assert_eq!(registry.names(), vec!["gems", "modules"]);
    let gems = registry.find("gems").expect("gems");
    assert_eq!(gems.ecosystem, Ecosystem::Ruby);
    assert_eq!(ResolvedSet::of(gems).dir, "apps/rb");
    let modules = registry.find("modules").expect("modules");
    assert_eq!(modules.ecosystem, Ecosystem::PowerShell);
    assert_eq!(Ecosystem::parse("ruby"), Some(Ecosystem::Ruby));
    assert_eq!(Ecosystem::Ruby.manifest_name(), "Gemfile");
    assert_eq!(Ecosystem::Ruby.supported_check(), "check");
    assert_eq!(Ecosystem::Ruby.supported_update(), "update");
    assert_eq!(
        Ecosystem::Ruby.supported_operations(),
        "check, update, audit"
    );
    assert_eq!(Ecosystem::parse("powershell"), Some(Ecosystem::PowerShell));
    assert_eq!(
        Ecosystem::PowerShell.manifest_name(),
        "PSGallery.requirements.psd1"
    );
    assert_eq!(Ecosystem::PowerShell.supported_check(), "check");
    assert_eq!(Ecosystem::PowerShell.supported_update(), "update");
    assert_eq!(Ecosystem::Uv.supported_operations(), "check, update, audit");
    assert_eq!(
        Ecosystem::Npm.supported_operations(),
        "check, update, audit"
    );
    assert_eq!(Ecosystem::parse("rubygems"), None);
    assert_eq!(Ecosystem::parse("PowerShell"), None);
}

#[test]
fn pinned_sets_must_declare_the_lock_beside_their_manifest() {
    let registry = pinned();
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-pinned-").unwrap();
    let workspace = scratch.path().to_path_buf();
    for name in ["gems", "modules"] {
        let set = ResolvedSet::of(registry.find(name).expect("set"));
        assert_eq!(check_backend_settings(&workspace, &set), Ok(()), "{name}");
    }
    for (ecosystem, manifest, lock, want) in [
        (
            "ruby",
            "apps/rb/Gemfile",
            "apps/rb/gems.locked",
            "apps/rb/ruby.lock.json",
        ),
        ("ruby", "Gemfile", "other/ruby.lock.json", "ruby.lock.json"),
        (
            "powershell",
            "tools/ps/PSGallery.requirements.psd1",
            "tools/ps/lock.json",
            "tools/ps/powershell.lock.json",
        ),
    ] {
        let kind = Ecosystem::parse(ecosystem).expect("known");
        let set = ResolvedSet::of(
            &hub_set("a", kind, strings(&[manifest]), strings(&[lock])).expect("valid"),
        );
        let error = check_backend_settings(&workspace, &set).expect_err("missing lock");
        assert_eq!(
            error,
            DependencySetsError::MissingPinnedLock {
                ecosystem: Ecosystem::parse(ecosystem).expect("known").name(),
                name: "a".to_owned(),
                path: want.to_owned(),
            },
            "{ecosystem} {lock}"
        );
        assert!(error.to_string().contains(want), "{error}");
    }
}

#[test]
fn pinned_packages_use_the_plain_charset() {
    let registry = pinned();
    for (set, package) in [
        ("gems", "rspec-core"),
        ("gems", "nokogiri"),
        ("gems", "Ruby_Gem.2"),
        ("modules", "Pester"),
        ("modules", "Az.Accounts"),
    ] {
        let resolved = resolve(&registry, &[format!("{set}:{package}")])
            .unwrap_or_else(|error| panic!("{set}:{package}: {error}"));
        assert_eq!(
            resolved[0].request,
            Selection::Packages(vec![package.to_owned()])
        );
    }
    for (set, package, reason) in [
        ("gems", "a b", RUBY_PACKAGE_CHARSET),
        ("gems", "rails@7", RUBY_PACKAGE_CHARSET),
        ("gems", "a;rm", RUBY_PACKAGE_CHARSET),
        ("modules", "Az/Accounts", POWERSHELL_PACKAGE_CHARSET),
        ("modules", "Az Accounts", POWERSHELL_PACKAGE_CHARSET),
    ] {
        assert_eq!(
            resolve(&registry, &[format!("{set}:{package}")]),
            Err(DependencySetsError::InvalidPackage {
                package: package.to_owned(),
                reason,
                set: set.to_owned(),
            }),
            "{set}:{package}"
        );
    }
}

fn cargo_sets() -> Registry {
    registry(&[
        (
            "crates",
            Ecosystem::Cargo,
            &["apps/rs/Cargo.toml"],
            &["apps/rs/Cargo.lock", "apps/rs/cargo-bazel-lock.json"],
        ),
        (
            "tool_crates",
            Ecosystem::Cargo,
            &["tools/rs/Cargo.toml"],
            &["tools/rs/Cargo.lock"],
        ),
    ])
}

const CARGO_EXT: &str =
    "crate = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\n";

const CARGO_HUBS: &str = "crate = use_extension(\"@rules_rust//crate_universe:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lockfile = \"//apps/rs:Cargo.lock\", lockfile = \"//apps/rs:cargo-bazel-lock.json\", manifests = [\"//apps/rs:Cargo.toml\"])\ncrate.from_cargo(name = \"tool_crates\", cargo_lockfile = \"//tools/rs:Cargo.lock\", manifests = [\"//tools/rs:Cargo.toml\"])\nuse_repo(crate, \"crates\", \"tool_crates\")\n";

fn cargo_hub_detail(module: &str, set: &ResolvedSet) -> String {
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-cargo-hub-").unwrap();
    fs::write(scratch.path().join(MODULE_BAZEL), module).expect("module");
    match check_backend_settings(scratch.path(), set) {
        Err(DependencySetsError::UnsupportedCargoHub {
            detail,
            name: _name,
            repository: _repository,
        }) => detail,
        other => panic!("expected UnsupportedCargoHub, got {other:?}"),
    }
}

#[test]
fn cargo_hubs_resolve_by_their_visible_name_and_refuse_everything_else() {
    let registry = cargo_sets();
    let crates = ResolvedSet::of(registry.find("crates").expect("crates"));
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-cargo-visible-").unwrap();
    let hub = |import: &str| {
        format!(
            "{CARGO_EXT}crate.from_cargo(name = \"crates\", cargo_lockfile = \"//apps/rs:Cargo.lock\", lockfile = \"//apps/rs:cargo-bazel-lock.json\", manifests = [\"//apps/rs:Cargo.toml\"])\n{import}"
        )
    };
    for (import, visible) in [
        ("use_repo(crate, \"crates\")\n", "crates"),
        ("use_repo(crate, deps = \"crates\")\n", "deps"),
    ] {
        fs::write(scratch.path().join(MODULE_BAZEL), hub(import)).expect("module");
        assert_eq!(check_backend_settings(scratch.path(), &crates), Ok(()));
        assert_eq!(
            cargo_fetch_repository(scratch.path(), &crates).as_deref(),
            Some(visible)
        );
    }
    assert!(cargo_hub_detail(CARGO_EXT, &crates).contains("no crate.from_cargo"));
    assert!(cargo_hub_detail(&hub(""), &crates).contains("use_repo"));
    let two = hub("use_repo(crate, \"crates\")\n").replace(
        "use_repo",
        "crate.from_cargo(name = \"crates\", cargo_lockfile = \"//apps/rs:Cargo.lock\", manifests = [\"//apps/rs:Cargo.toml\"])\nuse_repo",
    );
    assert!(cargo_hub_detail(&two, &crates).contains("2 crate.from_cargo"));
    let mismatch =
        hub("use_repo(crate, \"crates\")\n").replace("//apps/rs:Cargo.lock", "//other:Cargo.lock");
    assert!(cargo_hub_detail(&mismatch, &crates).contains("cargo_lockfile"));
    let unlisted =
        hub("use_repo(crate, \"crates\")\n").replace("cargo-bazel-lock.json", "other.json");
    assert!(cargo_hub_detail(&unlisted, &crates).contains("not listed in the set's locks"));
    let mut stray = crates;
    stray.manifests.push("stray/Cargo.toml".to_owned());
    assert!(
        cargo_hub_detail(&hub("use_repo(crate, \"crates\")\n"), &stray)
            .contains("stray/Cargo.toml")
    );
}

#[test]
fn cargo_sets_may_span_directories() {
    let set = hub_set(
        "a",
        Ecosystem::Cargo,
        strings(&["a/Cargo.toml", "b/Cargo.toml"]),
        strings(&["a/Cargo.lock"]),
    )
    .expect("valid");
    assert_eq!(set.manifests.len(), 2);
    assert_eq!(set.scopes, ["a", "b"]);
}

#[test]
fn cargo_sets_load_with_their_repository() {
    let registry = cargo_sets();
    assert_eq!(registry.names(), vec!["crates", "tool_crates"]);
    let crates = registry.find("crates").expect("crates");
    assert_eq!(crates.ecosystem, Ecosystem::Cargo);
    assert_eq!(crates.repository.as_deref(), Some("crates"));
    let resolved = ResolvedSet::of(crates);
    assert_eq!(resolved.dir, "apps/rs");
    assert_eq!(resolved.repository.as_deref(), Some("crates"));
    assert_eq!(Ecosystem::parse("cargo"), Some(Ecosystem::Cargo));
    assert_eq!(Ecosystem::Cargo.name(), "cargo");
    assert_eq!(Ecosystem::Cargo.manifest_name(), "Cargo.toml");
    assert_eq!(Ecosystem::Cargo.supported_check(), "check");
    assert_eq!(Ecosystem::Cargo.supported_update(), "update");
    assert_eq!(
        Ecosystem::Cargo.supported_operations(),
        "check, update, audit"
    );
    assert_eq!(Ecosystem::Cargo.advisory_family(), Some("cargo"));
    assert!(Ecosystem::Cargo.uses_repository());
    for other in [
        Ecosystem::Uv,
        Ecosystem::Npm,
        Ecosystem::Bazel,
        Ecosystem::Ruby,
        Ecosystem::PowerShell,
    ] {
        assert!(!other.uses_repository(), "{}", other.name());
    }
    let uv = two_uv();
    assert_eq!(uv.find("frontend").expect("frontend").repository, None);
}

#[test]
fn cargo_sets_must_declare_cargo_lock_beside_the_manifest() {
    let registry = cargo_sets();
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-cargo-").unwrap();
    let workspace = scratch.path().to_path_buf();
    fs::write(workspace.join(MODULE_BAZEL), CARGO_HUBS).expect("module");
    for name in ["crates", "tool_crates"] {
        let set = ResolvedSet::of(registry.find(name).expect("set"));
        assert_eq!(check_backend_settings(&workspace, &set), Ok(()), "{name}");
    }
    let set = ResolvedSet::of(
        &hub_set(
            "a",
            Ecosystem::Cargo,
            strings(&["a/Cargo.toml"]),
            strings(&["a/cargo-bazel-lock.json"]),
        )
        .expect("valid"),
    );
    assert_eq!(
        check_backend_settings(&workspace, &set),
        Err(DependencySetsError::MissingPinnedLock {
            ecosystem: "cargo",
            name: "a".to_owned(),
            path: "a/Cargo.lock".to_owned(),
        })
    );
}

#[test]
fn cargo_packages_use_the_crate_charset() {
    let registry = cargo_sets();
    for package in ["serde", "serde_json", "tokio-util", "Inflector"] {
        let resolved = resolve(&registry, &[format!("crates:{package}")])
            .unwrap_or_else(|error| panic!("{package}: {error}"));
        assert_eq!(
            resolved[0].request,
            Selection::Packages(vec![package.to_owned()])
        );
    }
    for package in ["serde@1.0.0", "a.b", "a b", "a;rm", "--locked", "_a", "a/b"] {
        assert_eq!(
            resolve(&registry, &[format!("crates:{package}")]),
            Err(DependencySetsError::InvalidPackage {
                package: package.to_owned(),
                reason: CARGO_PACKAGE_CHARSET,
                set: "crates".to_owned(),
            }),
            "{package}"
        );
    }
}
const MAVEN_MODULE_TEXT: &str = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"maven\", lock_file = \"//third_party:maven_install.json\")\nmaven.install(name = \"tool_maven\", lock_file = \"//tools:tool_install.json\")\nuse_repo(maven, \"maven\", \"tool_maven\")\n";

fn maven_sets() -> Registry {
    registry(&[
        (
            "maven",
            Ecosystem::Maven,
            &["third_party/libs.versions.toml"],
            &["third_party/maven_install.json"],
        ),
        (
            "tool_maven",
            Ecosystem::Maven,
            &["tools/libs.versions.toml"],
            &["tools/tool_install.json"],
        ),
        (
            "root",
            Ecosystem::Bazel,
            &["MODULE.bazel"],
            &["MODULE.bazel.lock"],
        ),
    ])
}

const SIGNED_LOCK: &str = "{\"__AUTOGENERATED_FILE_DO_NOT_MODIFY_THIS_FILE_MANUALLY\":\"x\",\"__INPUT_ARTIFACTS_HASH\":1,\"__RESOLVED_ARTIFACTS_HASH\":2}";

fn maven_workspace(module: &str, lock: &str) -> (dx_test_scratch::TempDir, ResolvedSet) {
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-maven-").unwrap();
    let root = scratch.path();
    fs::write(root.join("MODULE.bazel"), module).expect("module");
    fs::create_dir_all(root.join("third_party")).expect("dir");
    fs::write(root.join("third_party/maven_install.json"), lock).expect("lock");
    let registry = maven_sets();
    let set = ResolvedSet::of(registry.find("maven").expect("maven"));
    (scratch, set)
}

fn hub_detail(result: Result<(), DependencySetsError>) -> String {
    match result {
        Err(DependencySetsError::UnsupportedMavenHub {
            detail,
            name: _name,
            repository: _repository,
        }) => detail,
        other => panic!("expected UnsupportedMavenHub, got {other:?}"),
    }
}

#[test]
fn maven_sets_share_the_root_module_but_own_their_locks() {
    let registry = maven_sets();
    assert_eq!(registry.names(), vec!["maven", "root", "tool_maven"]);
    let jvm = registry.find("maven").expect("maven");
    assert_eq!(jvm.ecosystem, Ecosystem::Maven);
    assert_eq!(jvm.repository.as_deref(), Some("maven"));
    assert_eq!(Ecosystem::parse("maven"), Some(Ecosystem::Maven));
    assert_eq!(Ecosystem::Maven.manifest_name(), "libs.versions.toml");
    assert_eq!(
        Ecosystem::Maven.supported_operations(),
        "check, update, audit"
    );
    assert_eq!(Ecosystem::Maven.advisory_family(), Some("maven"));
    assert!(Ecosystem::Maven.uses_repository());
    assert!(matches!(
        try_registry(&[
            (
                "a",
                Ecosystem::Maven,
                &["third_party/libs.versions.toml"],
                &["third_party/maven_install.json"],
            ),
            (
                "b",
                Ecosystem::Maven,
                &["third_party/libs.versions.toml"],
                &["third_party/maven_install.json"],
            ),
        ]),
        Err(DependencySetsError::ConflictingOwnership {
            names: _names,
            path: _path
        })
    ));
}

#[test]
fn maven_packages_are_group_and_artifact() {
    let registry = maven_sets();
    let _ok_7 = resolve(&registry, &["maven:com.google.guava:guava".to_owned()]).unwrap();
    for package in ["guava", "a:", ":b", "a:b:1.0", "a b:c", "a;x:b"] {
        assert_eq!(
            resolve(&registry, &[format!("maven:{package}")]),
            Err(DependencySetsError::InvalidPackage {
                package: package.to_owned(),
                reason: MAVEN_PACKAGE_CHARSET,
                set: "maven".to_owned(),
            }),
            "{package}"
        );
    }
}

#[test]
fn maven_hub_must_exist_in_the_root_module() {
    let (scratch, set) = maven_workspace(MAVEN_MODULE_TEXT, "");
    let root = scratch.path();
    assert_eq!(check_backend_settings(root, &set), Ok(()));
    let cases = [
        (
            "bazel_dep(name = \"x\", version = \"1\")\n",
            "no maven.install",
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"maven\", lock_file = \"//third_party:maven_install.json\")\n",
            "use_repo",
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"maven\", lock_file = \"//third_party:maven_install.json\")\nuse_repo(maven, m2 = \"maven\")\n",
            "use_repo",
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"maven\")\nuse_repo(maven, \"maven\")\n",
            "literal lock_file",
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"maven\", lock_file = \"//other:lock.json\")\nuse_repo(maven, \"maven\")\n",
            "not listed",
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"maven\", lock_file = L)\nuse_repo(maven, \"maven\")\n",
            "literal name and lock_file",
        ),
        (
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"maven\", lock_file = \"//third_party:maven_install.json\")\nmaven.install(name = \"maven\", lock_file = \"//third_party:maven_install.json\")\nuse_repo(maven, \"maven\")\n",
            "2 maven.install",
        ),
    ];
    for (module, want) in cases {
        fs::write(root.join("MODULE.bazel"), module).expect("module");
        let detail = hub_detail(check_backend_settings(root, &set));
        assert!(detail.contains(want), "{detail} should contain {want}");
    }
    fs::write(root.join("MODULE.bazel"), MAVEN_MODULE_TEXT).expect("module");
    fs::remove_file(root.join("third_party/maven_install.json")).expect("rm");
    assert!(hub_detail(check_backend_settings(root, &set)).contains("does not exist"));
}

#[test]
fn a_catalog_set_without_a_rules_jvm_external_signature_uses_the_lock_step() {
    let (scratch, set) = maven_workspace(
        "bazel_dep(name = \"x\", version = \"1\")\n",
        "{\"__DX_INPUTS_SHA256\":\"00\"}",
    );
    let root = scratch.path();
    assert!(!maven_resolver_set(root, &set));
    fs::write(root.join("third_party/libs.versions.toml"), "[libraries]\n").expect("catalog");
    assert!(maven_resolver_set(root, &set));
    assert_eq!(check_backend_settings(root, &set), Ok(()));
    assert_eq!(check_lock_ready(root, &set), Ok(()));
    fs::write(root.join("third_party/maven_install.json"), SIGNED_LOCK).expect("lock");
    assert!(!maven_resolver_set(root, &set));
    assert!(hub_detail(check_backend_settings(root, &set)).contains("no maven.install"));
}

#[test]
fn maven_check_needs_a_signed_lock_and_fail_if_repin_required() {
    let (scratch, set) = maven_workspace(MAVEN_MODULE_TEXT, SIGNED_LOCK);
    let root = scratch.path();
    assert_eq!(check_lock_ready(root, &set), Ok(()));
    let lock = root.join("third_party/maven_install.json");
    for bad in [
        "",
        "{}",
        "not json",
        "[1]",
        "{\"__INPUT_ARTIFACTS_HASH\":1}",
        "{\"dependency_tree\":{}}",
    ] {
        fs::write(&lock, bad).expect("lock");
        assert!(
            hub_detail(check_lock_ready(root, &set)).contains("signatures"),
            "{bad}"
        );
    }
    fs::write(&lock, SIGNED_LOCK).expect("lock");
    for policy in ["False", "FLAG"] {
        let module = MAVEN_MODULE_TEXT.replacen(
            "maven_install.json\")",
            &format!("maven_install.json\", fail_if_repin_required = {policy})"),
            1,
        );
        fs::write(root.join("MODULE.bazel"), module).expect("module");
        assert!(hub_detail(check_lock_ready(root, &set)).contains("fail_if_repin_required"));
    }
    let module = MAVEN_MODULE_TEXT.replacen(
        "maven_install.json\")",
        "maven_install.json\", fail_if_repin_required = True)",
        1,
    );
    fs::write(root.join("MODULE.bazel"), module).expect("module");
    assert_eq!(check_lock_ready(root, &set), Ok(()));
    let registry = two_uv();
    let uv = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    assert_eq!(check_lock_ready(root, &uv), Ok(()));
}

const NUGET_LOCKS: [&str; 2] = [
    "third_party/dotnet/nuget.lock.json",
    "third_party/dotnet/paket.lock",
];

fn nuget_set(locks: &[&str]) -> DependencySet {
    hub_set(
        "dotnet",
        Ecosystem::Nuget,
        strings(&["third_party/dotnet/paket.dependencies"]),
        strings(locks),
    )
    .expect("valid")
}

#[test]
fn nuget_sets_load_with_paket_manifests() {
    let set = nuget_set(&NUGET_LOCKS);
    let registry = Registry {
        sets: vec![set.clone()],
    };
    let dotnet = &set;
    assert_eq!(dotnet.ecosystem, Ecosystem::Nuget);
    assert_eq!(Ecosystem::parse("nuget"), Some(Ecosystem::Nuget));
    assert_eq!(Ecosystem::Nuget.manifest_name(), "paket.dependencies");
    assert_eq!(
        Ecosystem::Nuget.supported_operations(),
        "check, update, audit"
    );
    assert_eq!(Ecosystem::Nuget.advisory_family(), Some("nuget"));
    assert!(!Ecosystem::Nuget.uses_repository());
    assert!(matches!(
        hub_set(
            "dotnet",
            Ecosystem::Nuget,
            strings(&["third_party/dotnet/packages.config"]),
            strings(&NUGET_LOCKS),
        ),
        Err(DependencySetsError::InvalidManifest {
            ecosystem: _ecosystem,
            name: _name,
            path: _path,
            want: _want
        })
    ));
    let _ok_8 = resolve(&registry, &["dotnet:Newtonsoft.Json".to_owned()]).unwrap();
    for package in ["a b", "a;b", "a/b"] {
        assert_eq!(
            resolve(&registry, &[format!("dotnet:{package}")]),
            Err(DependencySetsError::InvalidPackage {
                package: package.to_owned(),
                reason: NUGET_PACKAGE_CHARSET,
                set: "dotnet".to_owned(),
            }),
            "{package}"
        );
    }
}

const GO_SUM: [&str; 1] = ["third_party/go/go.sum"];

fn go_set(manifest: &str, locks: &[&str]) -> Result<DependencySet, DependencySetsError> {
    hub_set("go", Ecosystem::Go, strings(&[manifest]), strings(locks))
}

const GO_MODULE: &str = "bazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";

const GO_MOD_TEXT: &str =
    "module example.com/m\n\ngo 1.22\n\nrequire github.com/google/go-cmp v0.7.0\n";

fn go_workspace(
    locks: &[&str],
    module: &str,
    go_mod: &str,
) -> (dx_test_scratch::TempDir, ResolvedSet) {
    let scratch = dx_test_scratch::scratch("dx-dependency-sets-go-").unwrap();
    let root = scratch.path();
    fs::write(root.join("MODULE.bazel"), module).expect("module");
    fs::create_dir_all(root.join("third_party/go")).expect("dir");
    fs::write(root.join("third_party/go/go.mod"), go_mod).expect("go.mod");
    let set = go_set("third_party/go/go.mod", locks).expect("valid");
    (scratch, ResolvedSet::of(&set))
}

fn go_detail(result: Result<(), DependencySetsError>) -> String {
    match result {
        Err(DependencySetsError::UnsupportedGoLayout {
            detail,
            name: _name,
        }) => detail,
        other => panic!("expected UnsupportedGoLayout, got {other:?}"),
    }
}

#[test]
fn go_sets_load_with_go_mod_manifests() {
    let registry = Registry {
        sets: vec![go_set("third_party/go/go.mod", &GO_SUM).expect("valid")],
    };
    let set = registry.find("go").expect("go");
    assert_eq!(set.ecosystem, Ecosystem::Go);
    assert_eq!(Ecosystem::parse("go"), Some(Ecosystem::Go));
    assert_eq!(Ecosystem::Go.manifest_name(), "go.mod");
    assert_eq!(Ecosystem::Go.supported_operations(), "check, update, audit");
    assert_eq!(Ecosystem::Go.advisory_family(), Some("go"));
    assert!(!Ecosystem::Go.uses_repository());
    assert!(matches!(
        go_set("third_party/go/go.work", &GO_SUM),
        Err(DependencySetsError::InvalidManifest {
            ecosystem: _ecosystem,
            name: _name,
            path: _path,
            want: _want
        })
    ));
    let _ok_9 = resolve(&registry, &["go:github.com/google/go-cmp".to_owned()]).unwrap();
    assert!(matches!(
        resolve(&registry, &["go:a b".to_owned()]),
        Err(DependencySetsError::InvalidPackage {
            package: _package,
            reason: _reason,
            set: _set
        })
    ));
}

#[test]
fn go_layout_accepts_one_go_mod_with_go_sum() {
    let (scratch, set) = go_workspace(&GO_SUM, GO_MODULE, GO_MOD_TEXT);
    assert_eq!(check_backend_settings(scratch.path(), &set), Ok(()));
}

#[test]
fn go_layout_refuses_what_staging_cannot_reproduce() {
    let (scratch, set) = go_workspace(&["third_party/go/go.work.sum"], GO_MODULE, GO_MOD_TEXT);
    assert!(matches!(
        check_backend_settings(scratch.path(), &set),
        Err(DependencySetsError::MissingPinnedLock {
            ecosystem: _ecosystem,
            name: _name,
            path: _path
        })
    ));
    let extra: &[&str] = &["third_party/go/go.sum", "third_party/go/go.work.sum"];
    let replaced = format!("{GO_MOD_TEXT}\nreplace example.com/x => ../x\n");
    let with_env =
        format!("{GO_MODULE}\ngo_deps.config(go_env = {{\"GOPRIVATE\": \"corp.example.com\"}})\n");
    let cases: [(&[&str], &str, &str, &str); 4] = [
        (&GO_SUM, with_env.as_str(), GO_MOD_TEXT, "go_env"),
        (extra, GO_MODULE, GO_MOD_TEXT, "exactly"),
        (&GO_SUM, GO_MODULE, replaced.as_str(), "local path"),
        (&GO_SUM, GO_MODULE, "not a go.mod {", "cannot parse"),
    ];
    for (locks, module, go_mod, want) in cases {
        let (scratch_7, set_2) = go_workspace(locks, module, go_mod);
        let detail = go_detail(check_backend_settings(scratch_7.path(), &set_2));
        assert!(detail.contains(want), "{want}: {detail}");
    }
}
