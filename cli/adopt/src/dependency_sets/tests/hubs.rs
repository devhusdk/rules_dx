use super::{NPM_EXT, UV_EXT, found};
use crate::SourceTree;
use crate::dependency_sets::layouts::{check_cabal_layout, check_opam_layout};
use crate::dependency_sets::validation::validate_package;
use crate::dependency_sets::{
    Ecosystem, MODULE_BAZEL, ResolvedSet, check_backend_settings, discover, load,
    unbuilt_cargo_packages,
};
use std::fs;
use std::path::Path;

const CRATE_EXT: &str = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\n";

const MAVEN_EXT: &str =
    "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n";

const CPAN_SNAPSHOT: &str = "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Try-Tiny-0.31\n    pathname: E/ET/ETHER/Try-Tiny-0.31.tar.gz\n";

#[test]
fn cargo_hubs_become_sets_with_the_workspace_manifest_first() {
    let module = format!(
        "{CRATE_EXT}crate.from_cargo(name = \"dx_crates\", cargo_lock = \"//b:Cargo.lock\", cargo_toml = \"//b:Cargo.toml\")\ncrate.from_cargo(name = \"nolock\", cargo_toml = \"//c:Cargo.toml\")\n"
    );
    let registry = found(
        &module,
        &[
            (
                "b/Cargo.toml",
                "[workspace]\nmembers = [\"./a\", \"libs/*\", \"gone\", \".\"]\n",
            ),
            ("b/a/Cargo.toml", "[package]\nname = \"a\"\n"),
        ],
    );
    assert_eq!(registry.names(), vec!["dx_crates"]);
    let set = registry.find("dx_crates").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::Cargo);
    assert_eq!(set.manifests, ["b/Cargo.toml", "b/a/Cargo.toml"]);
    assert_eq!(set.locks, ["b/Cargo.lock"]);
    assert_eq!(set.scopes, ["b", "b/a"]);
    assert_eq!(set.repository.as_deref(), Some("dx_crates"));
    assert_eq!(ResolvedSet::of(set).dir, "b");
}

#[test]
fn cargo_member_globs_expand_and_skip_excluded_matches() {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-globs-");
    let root = scratch.path();
    let package = |name: &str| format!("[package]\nname = \"{name}\"\n");
    for (rel, text) in [
        (
            MODULE_BAZEL,
            format!("{CRATE_EXT}crate.from_cargo(name = \"crates\", cargo_lock = \"//rs:Cargo.lock\", cargo_toml = \"//rs:Cargo.toml\")\n"),
        ),
        (
            "rs/Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\", \"tools/*/cli\", \"./pinned\", \"deep/**\"]\nexclude = [\"crates/skip\", \"pinned\", \"deep/a/b\"]\n".to_owned(),
        ),
        ("rs/crates/b/Cargo.toml", package("b")),
        ("rs/crates/a/Cargo.toml", package("a")),
        ("rs/crates/skip/Cargo.toml", package("skip")),
        ("rs/crates/docs/README.md", String::new()),
        ("rs/crates/a/inner/Cargo.toml", package("inner")),
        ("rs/tools/x/cli/Cargo.toml", package("x")),
        ("rs/tools/x/Cargo.toml", package("tools-x")),
        ("rs/pinned/Cargo.toml", package("pinned")),
        ("rs/deep/a/Cargo.toml", package("deep-a")),
        ("rs/deep/a/b/Cargo.toml", package("deep-b")),
        ("rs/deep/a/b/c/Cargo.toml", package("deep-c")),
    ] {
        drop(dx_testing::write_at(root, rel, text));
    }
    let registry = load(root).expect("loads").expect("hubs");
    assert_eq!(
        registry.find("crates").expect("set").manifests,
        [
            "rs/Cargo.toml",
            "rs/crates/a/Cargo.toml",
            "rs/crates/b/Cargo.toml",
            "rs/tools/x/cli/Cargo.toml",
            "rs/pinned/Cargo.toml",
            "rs/deep/a/Cargo.toml",
        ]
    );
    assert_eq!(
        unbuilt_cargo_packages(&SourceTree::changing(root)),
        [
            "rs/crates/a",
            "rs/crates/b",
            "rs/tools/x/cli",
            "rs/pinned",
            "rs/deep/a"
        ]
    );
}

#[test]
fn cargo_recursive_member_globs_do_not_follow_directory_links() {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-glob-cycle-");
    let root = scratch.path();
    for (rel, text) in [
        (
            MODULE_BAZEL,
            format!(
                "{CRATE_EXT}crate.from_cargo(name = \"crates\", cargo_lock = \"//rs:Cargo.lock\", cargo_toml = \"//rs:Cargo.toml\")\n"
            ),
        ),
        (
            "rs/Cargo.toml",
            "[workspace]\nmembers = [\"crates/**\"]\n".to_owned(),
        ),
        (
            "rs/crates/a/Cargo.toml",
            "[package]\nname = \"a\"\n".to_owned(),
        ),
        (
            "outside/b/Cargo.toml",
            "[package]\nname = \"b\"\n".to_owned(),
        ),
    ] {
        drop(dx_testing::write_at(root, rel, text));
    }
    for (target, link) in [
        ("rs/crates", "rs/crates/a/up"),
        ("outside", "rs/crates/linked"),
    ] {
        dx_os_sys_core::fs::link_dir(&root.join(target), &root.join(link)).expect("directory link");
    }
    let registry = load(root).expect("loads").expect("hubs");
    assert_eq!(
        registry.find("crates").expect("set").manifests,
        ["rs/Cargo.toml", "rs/crates/a/Cargo.toml"]
    );
}

#[test]
fn unbuilt_cargo_packages_lists_member_dirs_without_a_build_file() {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-unbuilt-");
    let root = scratch.path();
    for (rel, text) in [
        (
            MODULE_BAZEL,
            format!(
                "{CRATE_EXT}crate.from_cargo(name = \"crates\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\n"
            ),
        ),
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"new\", \"built\", \"legacy\", \"virtual\"]\n".to_owned(),
        ),
        ("new/Cargo.toml", "[package]\nname = \"new\"\n".to_owned()),
        (
            "built/Cargo.toml",
            "[package]\nname = \"built\"\n".to_owned(),
        ),
        ("built/BUILD.bazel", String::new()),
        (
            "legacy/Cargo.toml",
            "[package]\nname = \"legacy\"\n".to_owned(),
        ),
        ("legacy/BUILD", String::new()),
        ("virtual/Cargo.toml", "[workspace]\n".to_owned()),
    ] {
        drop(dx_testing::write_at(root, rel, text));
    }
    let tree = SourceTree::changing(root);
    assert_eq!(unbuilt_cargo_packages(&tree), ["new"]);
    fs::remove_file(root.join(MODULE_BAZEL)).expect("rm");
    assert_eq!(unbuilt_cargo_packages(&tree), Vec::<String>::new());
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
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-cabal-");
    let root = scratch.path();
    fs::create_dir_all(root.join("hs")).expect("dir");
    fs::write(
        root.join("hs/cabal.project.freeze"),
        "constraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n",
    )
    .expect("freeze");
    fs::write(
        root.join("hs/cabal.project"),
        "packages: https://hackage.haskell.org/package/safe-tool-1.0/safe-tool-1.0.tar.gz\n  .\nindex-state: 2026-10-01T00:00:00Z\n",
    )
    .expect("project");
    let sidecar = |safe: &str| {
        format!(
            "{{\"packages\":[{{\"name\":\"base\",\"version\":\"4.20.2.0\"}},{{\"name\":\"safe\",\"version\":\"{safe}\"}},{{\"name\":\"safe-tool\",\"version\":\"1.0\",\"archives\":[{{\"urls\":[\"https://hackage.haskell.org/package/safe-tool-1.0/safe-tool-1.0.tar.gz\"]}}]}}]}}"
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

fn cpan_workspace(lock: &str) -> (dx_test_scratch::TempDir, ResolvedSet) {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-cpan-");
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
fn padded_archive_pub_sets_have_a_manifest_and_a_lock_on_disk() {
    let read = |rel: &str| fs::read_to_string(rel).map_err(|error| error.to_string());
    let module = read(MODULE_BAZEL).expect("module");
    let registry = discover(&module, &read).expect("valid hubs").expect("hubs");
    for name in ["dx_dart_padded_archive", "dx_flutter_padded_archive"] {
        let set = registry.find(name).expect(name);
        assert_eq!(set.ecosystem, Ecosystem::Pub, "{name}");
        for path in set.manifests.iter().chain(&set.locks) {
            assert!(Path::new(path).is_file(), "{name}: {path} does not exist");
        }
    }
}
