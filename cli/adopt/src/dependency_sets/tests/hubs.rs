use super::{NPM_EXT, UV_EXT, discovered, found, two_uv};
use crate::dependency_sets::layouts::{check_cabal_layout, check_opam_layout};
use crate::dependency_sets::validation::{hub_set, validate_package};
use crate::dependency_sets::{
    DependencySet, DependencySetsError, Ecosystem, MODULE_BAZEL, ResolvedSet, STACK_LOCK,
    check_backend_settings, check_files, discover, discover_with_dirs, load, missing_opam_lock,
    unbuilt_lock_packages,
};
use crate::{AdoptError, SourceTree, plan_pnpm_settings};
use dx_error::Location;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

const CRATE_EXT: &str = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\n";

const MAVEN_EXT: &str =
    "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n";

const OPAM_MODULE: &str = "opam = use_extension(\"//ocaml:extensions.bzl\", \"opam\")\nopam.lock(name = \"app_opam\", lock = \"//ocaml/app:opam.lock.json\")\n";

const CABAL_MODULE: &str = "cabal = use_extension(\"//haskell:extensions.bzl\", \"cabal\")\ncabal.lock(name = \"hackage\", lock = \"//hs:cabal.lock.json\")\n";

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
    assert_eq!(set.repository.as_deref(), Some("dx_crates"));
    assert_eq!(ResolvedSet::of(set).dir, "b");
}

#[test]
fn cargo_members_outside_the_workspace_directory_have_plain_paths() {
    let module = format!(
        "{CRATE_EXT}crate.from_cargo(name = \"crates\", cargo_lock = \"//rs/app:Cargo.lock\", cargo_toml = \"//rs/app:Cargo.toml\")\n"
    );
    let registry = found(
        &module,
        &[
            (
                "rs/app/Cargo.toml",
                "[workspace]\nmembers = [\"../lib\", \"../app/../lib\"]\n",
            ),
            ("rs/lib/Cargo.toml", "[package]\nname = \"lib\"\n"),
        ],
    );
    assert_eq!(
        registry.find("crates").expect("set").manifests,
        ["rs/app/Cargo.toml", "rs/lib/Cargo.toml"]
    );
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
        unbuilt(root),
        Ok(dx_testing::cli::strings(&[
            "rs",
            "rs/crates/a",
            "rs/crates/b",
            "rs/tools/x/cli",
            "rs/pinned",
            "rs/deep/a"
        ]))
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
fn unbuilt_lock_packages_lists_the_folder_of_a_nested_lock() {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-unbuilt-lock-");
    let root = scratch.path();
    for (rel, text) in [
        (
            MODULE_BAZEL,
            format!(
                "{CRATE_EXT}crate.from_cargo(name = \"crates_rs\", cargo_lock = \"//rs:Cargo.lock\", cargo_toml = \"//rs:Cargo.toml\")\n"
            ),
        ),
        ("rs/Cargo.toml", "[workspace]\nmembers = []\n".to_owned()),
    ] {
        drop(dx_testing::write_at(root, rel, text));
    }
    assert_eq!(unbuilt(root), Ok(vec!["rs".to_owned()]));
}

#[test]
fn unbuilt_lock_packages_lists_member_dirs_without_a_build_file() {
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
    assert_eq!(unbuilt(root), Ok(vec!["new".to_owned()]));
    fs::remove_file(root.join(MODULE_BAZEL)).expect("rm");
    assert_eq!(unbuilt(root), Ok(Vec::new()));
}

#[test]
fn unbuilt_lock_packages_lists_the_folder_of_a_go_mod() {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-unbuilt-go-");
    let root = scratch.path();
    let folder = |name: &str| {
        format!(
            "go_{name} = use_extension(\"@rules_dx//go:extensions.bzl\", \"go\", isolate = True)\ngo_{name}.from_file(go_mod = \"//{name}:go.mod\")\n"
        )
    };
    for (rel, text) in [
        (MODULE_BAZEL, ["new", "built", "gone"].map(folder).concat()),
        ("new/go.mod", String::new()),
        ("built/go.mod", String::new()),
        ("built/BUILD.bazel", String::new()),
    ] {
        drop(dx_testing::write_at(root, rel, text));
    }
    assert_eq!(unbuilt(root), Ok(vec!["new".to_owned()]));
}

#[test]
fn unbuilt_lock_packages_lists_the_folders_that_uv_and_pnpm_labels_name() {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-unbuilt-hubs-");
    let root = scratch.path();
    for (rel, text) in [
        (
            MODULE_BAZEL,
            "uv = use_extension(\"@rules_dx//python:extensions.bzl\", \"uv\")\n\
             uv.project(hub_name = \"pypi_api\", pyproject = \"//api:pyproject.toml\", lock = \"//api:uv.lock\")\n\
             uv.project(hub_name = \"pypi_built\", pyproject = \"//built:pyproject.toml\", lock = \"//built:uv.lock\")\n\
             uv.project(hub_name = \"pypi_below\", pyproject = \"//:below/pyproject.toml\", lock = \"//:below/uv.lock\")\n\
             npm = use_extension(\"@rules_dx//javascript:extensions.bzl\", \"npm\")\n\
             npm.npm_translate_lock(name = \"npm_web\", pnpm_lock = \"//web:pnpm-lock.yaml\")\n",
        ),
        ("api/pyproject.toml", ""),
        ("api/uv.lock", ""),
        ("built/pyproject.toml", ""),
        ("built/uv.lock", ""),
        ("built/BUILD.bazel", ""),
        ("below/pyproject.toml", ""),
        ("below/uv.lock", ""),
        ("web/pnpm-lock.yaml", ""),
    ] {
        drop(dx_testing::write_at(root, rel, text));
    }
    assert_eq!(unbuilt(root), Ok(vec!["web".to_owned(), "api".to_owned()]));
}

type Paths = Result<Vec<String>, String>;

struct Manifest {
    absent: &'static [&'static str],
    broken: Result<&'static [&'static str], &'static str>,
    bytes: &'static [u8],
    read: fn(&Path) -> Paths,
    rel: &'static str,
}

fn blamed(error: DependencySetsError) -> String {
    match error {
        DependencySetsError::InvalidToml { rel, .. }
        | DependencySetsError::NotUtf8 { rel, .. }
        | DependencySetsError::Read { rel, .. } => rel,
        other => format!("{other:?}"),
    }
}

fn manifests_of(root: &Path, name: &str) -> Paths {
    let registry = load(root).map_err(blamed)?.expect("hubs");
    Ok(registry.find(name).expect(name).manifests.clone())
}

fn cargo_set(root: &Path) -> Result<DependencySet, String> {
    let registry = load(root).map_err(blamed)?.expect("hubs");
    Ok(registry.find("crates").expect("crates").clone())
}

fn cargo_manifests(root: &Path) -> Paths {
    let set = cargo_set(root)?;
    set.unread
        .map_or(Ok(set.manifests), |error| Err(blamed(error)))
}

fn cargo_hub(root: &Path) -> Paths {
    check_backend_settings(root, &ResolvedSet::of(&cargo_set(root)?))
        .map(|()| Vec::new())
        .map_err(blamed)
}

fn unbuilt(root: &Path) -> Paths {
    unbuilt_lock_packages(&SourceTree::changing(root))
        .map_err(blamed)?
        .into_iter()
        .map(|package| package.map_err(|unread| blamed(unread.error)))
        .collect()
}

fn uv_parents(root: &Path) -> Paths {
    let frontend = ResolvedSet::of(two_uv().find("frontend").expect("frontend"));
    check_backend_settings(root, &frontend)
        .map(|()| Vec::new())
        .map_err(blamed)
}

fn pnpm_settings(root: &Path) -> Paths {
    plan_pnpm_settings(&SourceTree::changing(root)).map_err(|error| match error {
        AdoptError::ParseFile { path, .. } | AdoptError::ReadFile { path, .. } => path,
        other => format!("{other:?}"),
    })
}

const BROKEN_MANIFESTS: &[Manifest] = &[
    Manifest {
        absent: &["rs/Cargo.toml"],
        broken: Err("rs/Cargo.toml"),
        bytes: b"[workspace\n",
        read: cargo_manifests,
        rel: "rs/Cargo.toml",
    },
    Manifest {
        absent: &["rs/Cargo.toml"],
        broken: Err("rs/Cargo.toml"),
        bytes: b"\xff",
        read: cargo_manifests,
        rel: "rs/Cargo.toml",
    },
    Manifest {
        absent: &["rs/Cargo.toml"],
        broken: Err("rs/Cargo.toml"),
        bytes: b"[workspace]\nmembers = [\"[\"]\n",
        read: cargo_manifests,
        rel: "rs/Cargo.toml",
    },
    Manifest {
        absent: &[],
        broken: Err("rs/Cargo.toml"),
        bytes: b"[workspace\n",
        read: cargo_hub,
        rel: "rs/Cargo.toml",
    },
    Manifest {
        absent: &[],
        broken: Err("rs/Cargo.toml"),
        bytes: b"[workspace\n",
        read: unbuilt,
        rel: "rs/Cargo.toml",
    },
    Manifest {
        absent: &["rs/Cargo.toml"],
        broken: Ok(&["rs/Cargo.toml", "rs/a/Cargo.toml"]),
        bytes: b"\xff",
        read: cargo_manifests,
        rel: "rs/a/Cargo.toml",
    },
    Manifest {
        absent: &["rs"],
        broken: Err("rs/a/Cargo.toml"),
        bytes: b"\xff",
        read: unbuilt,
        rel: "rs/a/Cargo.toml",
    },
    Manifest {
        absent: &["rs"],
        broken: Err("rs/a/Cargo.toml"),
        bytes: b"[package\n",
        read: unbuilt,
        rel: "rs/a/Cargo.toml",
    },
    Manifest {
        absent: &["ex/rebar.config"],
        broken: Ok(&["ex/mix.exs"]),
        bytes: b"\xff",
        read: |root| manifests_of(root, "hexes"),
        rel: "ex/mix.exs",
    },
    Manifest {
        absent: &["d/dub.sdl"],
        broken: Ok(&["d/dub.json"]),
        bytes: b"\xff",
        read: |root| manifests_of(root, "dubs"),
        rel: "d/dub.json",
    },
    Manifest {
        absent: &[],
        broken: Err("pyproject.toml"),
        bytes: b"[tool\n",
        read: uv_parents,
        rel: "pyproject.toml",
    },
    Manifest {
        absent: &[],
        broken: Err("pyproject.toml"),
        bytes: b"\xff",
        read: uv_parents,
        rel: "pyproject.toml",
    },
    Manifest {
        absent: &["web/pnpm-workspace.yaml"],
        broken: Err("web/package.json"),
        bytes: b"{",
        read: pnpm_settings,
        rel: "web/package.json",
    },
];

#[test]
fn a_broken_manifest_is_not_treated_as_absent() {
    let module = format!(
        "{CRATE_EXT}crate.from_cargo(name = \"crates\", cargo_lock = \"//rs:Cargo.lock\", cargo_toml = \"//rs:Cargo.toml\")\nuse_repo(crate, \"crates\")\nhex = use_extension(\"//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"hexes\", lock = \"//ex:hex.lock.json\")\ndub = use_extension(\"@rules_dx//d:extensions.bzl\", \"dub\")\ndub.lock(name = \"dubs\", lock = \"//d:dub.lock.json\")\n{NPM_EXT}npm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//web:pnpm-lock.yaml\")\n"
    );
    for case in BROKEN_MANIFESTS {
        let scratch = dx_test_scratch::tempdir("dx-dependency-sets-broken-");
        let root = scratch.path();
        for (rel, text) in [
            (MODULE_BAZEL, module.as_str()),
            ("rs/Cargo.toml", "[workspace]\nmembers = [\"a\"]\n"),
            ("rs/a/Cargo.toml", "[package]\nname = \"a\"\n"),
            ("ex/BUILD.bazel", ""),
            ("ex/rebar.config", "{deps, []}.\n"),
            ("d/BUILD.bazel", ""),
            ("d/dub.sdl", ""),
            ("web/BUILD.bazel", ""),
            ("web/pnpm-lock.yaml", ""),
            ("apps/frontend/pyproject.toml", "[project]\n"),
        ] {
            drop(dx_testing::write_at(root, rel, text));
        }
        let shown = format!("{} {:?}", case.rel, case.bytes.escape_ascii().to_string());
        let broken = dx_testing::write_at(root, case.rel, case.bytes);
        assert_eq!(
            (case.read)(root),
            case.broken
                .map(dx_testing::cli::strings)
                .map_err(str::to_owned),
            "{shown}"
        );
        fs::remove_file(broken).expect("rm");
        assert_eq!(
            (case.read)(root),
            Ok(dx_testing::cli::strings(case.absent)),
            "{shown} removed"
        );
    }
}

#[test]
fn a_cargo_workspace_dx_cannot_read_keeps_every_set() {
    let module = format!(
        "{CRATE_EXT}crate.from_cargo(name = \"crates\", cargo_lock = \"//rs:Cargo.lock\", cargo_toml = \"//rs:Cargo.toml\")\n{NPM_EXT}npm.npm_translate_lock(name = \"web\", pnpm_lock = \"//web:pnpm-lock.yaml\")\n"
    );
    for (cargo_toml, named) in [
        ("[workspace\n", ["rs/Cargo.toml", "line 1"]),
        (
            "[workspace]\nmembers = [\"[\"]\n",
            ["rs/Cargo.toml", "workspace.members"],
        ),
        (
            "[workspace]\nmembers = [\"crates/*\"]\n",
            ["rs/crates", "no access"],
        ),
    ] {
        let registry = discover_with_dirs(
            &module,
            &|rel: &str| match rel {
                "rs/Cargo.toml" => Ok(cargo_toml.to_owned()),
                _ => Err(ErrorKind::NotFound.into()),
            },
            &|_: &str| Err(io::Error::other("no access")),
            &|_: &str| Ok(Vec::new()),
        )
        .expect(cargo_toml)
        .expect(cargo_toml);
        assert_eq!(registry.names(), ["crates", "web"], "{cargo_toml}");
        let unread: Vec<String> = registry
            .sets
            .iter()
            .filter_map(|set| Some(format!("{}: {}", set.name, set.unread.as_ref()?)))
            .collect();
        assert_eq!(unread.len(), 1, "{unread:?}");
        for part in core::iter::once(&"crates: ").chain(&named) {
            assert!(unread[0].contains(part), "{part}: {unread:?}");
        }
    }
}

#[test]
fn a_pubspec_dx_cannot_read_marks_only_its_own_set() {
    let module = ["app", "gone", "tool"]
        .map(|name| {
            let hub = dx_families::hub("pub").expect("hub");
            format!(
                "pub = use_extension(\"{}\", \"pub\")\npub.from_lock(name = \"{name}\", lock = \"//{name}:pubspec.lock\")\n",
                hub.extension
            )
        })
        .concat();
    let registry = discover(&module, &|rel: &str| match rel {
        "app/pubspec.yaml" => Err(ErrorKind::InvalidData.into()),
        "tool/pubspec.yaml" => Ok("name: tool\n".to_owned()),
        _ => Err(ErrorKind::NotFound.into()),
    })
    .expect("valid hubs")
    .expect("hubs");
    assert_eq!(registry.names(), ["app", "gone", "tool"]);
    let unread: Vec<(&str, bool)> = registry
        .sets
        .iter()
        .filter_map(|set| {
            let error = set.unread.as_ref()?;
            Some((
                set.name.as_str(),
                matches!(*error, DependencySetsError::NotUtf8 { ref rel, .. } if rel == "app/pubspec.yaml"),
            ))
        })
        .collect();
    assert_eq!(unread, [("app", true)]);
}

#[test]
fn maven_installs_with_a_lock_file_become_sets() {
    let module = format!(
        "{MAVEN_EXT}maven.from_toml(libs_versions_toml = \"//third_party:gradle/libs.versions.toml\")\nmaven.install(lock_file = \"//third_party:maven_install.json\")\nmaven.install(name = \"tool\", artifacts = [\"a:b:1\"], lock_file = \"//tools:tool_install.json\")\nmaven.install(name = \"nolock\")\n"
    );
    let registry = found(&module, &[]);
    assert_eq!(registry.names(), vec!["maven", "tool"]);
    assert_eq!(
        registry.find("tool").expect("tool").manifests,
        [MODULE_BAZEL]
    );
    let set = registry.find("maven").expect("maven");
    assert_eq!(set.ecosystem, Ecosystem::Maven);
    assert_eq!(set.manifests, ["third_party/gradle/libs.versions.toml"]);
    assert_eq!(set.locks, ["third_party/maven_install.json"]);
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
fn an_npm_hub_whose_lock_is_not_a_pnpm_lock_is_refused() {
    for lock in ["yarn.lock", "package-lock.json", "web.yaml"] {
        let module = format!(
            "{NPM_EXT}npm.npm_translate_lock(name = \"web\", pnpm_lock = \"//apps/web:{lock}\")\n"
        );
        let error = discovered(&module, &[]).expect_err(lock);
        assert_eq!(
            error,
            DependencySetsError::InvalidLock {
                name: "web".to_owned(),
                path: format!("apps/web/{lock}"),
                want: Ecosystem::Npm.lockfile(),
            }
        );
        assert_eq!(error.location(), Some(Location::new(MODULE_BAZEL)));
        let message = error.to_string();
        for part in ["\"web\"", lock, "`pnpm import`"] {
            assert!(message.contains(part), "{part}: {message}");
        }
    }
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
    let root = registry.find("pypi").expect("root");
    assert_eq!(root.manifests, ["pyproject.toml"]);
    assert_eq!(root.locks, ["uv.lock"]);
}

#[test]
fn a_uv_hub_named_after_its_folder_names_its_set() {
    let module = format!(
        "{UV_EXT}uv.project(hub_name = \"pypi_apps_api\", lock = \"//apps/api:uv.lock\", pyproject = \"//apps/api:pyproject.toml\")\nuv.project(hub_name = \"deps\", lock = \"//web:uv.lock\", pyproject = \"//web:pyproject.toml\")\n"
    );
    assert_eq!(found(&module, &[]).names(), ["deps-web", "pypi_apps_api"]);
}

#[test]
fn opam_sets_name_the_files_beside_their_lock_whatever_the_lock_holds() {
    let whole = r#"{"ecosystem": "opam", "inputs": {"app.opam": "00", "app.opam.locked": "11"}, "packages": []}"#;
    let locks: [(&str, Option<&[u8]>); 4] = [
        ("whole", Some(whole.as_bytes())),
        ("missing", None),
        ("merge conflict", Some(b"<<<<<<< HEAD\n{}\n")),
        ("not UTF-8", Some(b"\xff\xfe")),
    ];
    for (case, lock) in locks {
        let scratch = dx_test_scratch::tempdir("dx-dependency-sets-opam-");
        let root = scratch.path();
        let app = root.join("ocaml/app");
        fs::create_dir_all(app.join("nested.opam")).expect(case);
        for name in [".opam", "README.md", "app.opam", "app.opam.locked"] {
            fs::write(app.join(name), "").expect(case);
        }
        if let Some(bytes) = lock {
            fs::write(app.join("opam.lock.json"), bytes).expect(case);
        }
        fs::write(root.join(MODULE_BAZEL), OPAM_MODULE).expect(case);
        let registry = load(root).expect(case).expect(case);
        let set = registry.find("app_opam").expect(case);
        assert_eq!(set.ecosystem, Ecosystem::Opam, "{case}");
        assert_eq!(set.manifests, ["ocaml/app/app.opam"], "{case}");
        assert_eq!(
            set.locks,
            ["ocaml/app/app.opam.locked", "ocaml/app/opam.lock.json"],
            "{case}"
        );
        assert_eq!(check_opam_layout(&ResolvedSet::of(set)), Ok(()), "{case}");
    }
}

#[test]
fn an_opam_manifest_ends_in_lower_case_opam_after_a_name() {
    for (file, valid) in [
        ("app.opam", true),
        ("app.OPAM", false),
        (".opam", false),
        ("app.opam.locked", false),
    ] {
        let manifest = format!("ocaml/app/{file}");
        let set = hub_set("app_opam", Ecosystem::Opam, vec![manifest.clone()], vec![]);
        match set {
            Ok(set) => assert!(valid, "{file}: {set:?}"),
            Err(DependencySetsError::InvalidManifest { path, .. }) => {
                assert!(!valid, "{file}");
                assert_eq!(path, manifest);
            }
            Err(error) => panic!("{file}: {error}"),
        }
    }
}

#[test]
fn an_opam_set_names_the_opam_locked_file_it_lacks() {
    let cases: [(&[&str], Option<&str>); 6] = [
        (&["app.opam", "app.opam.locked"], None),
        (&["app.opam.locked"], None),
        (&["app.opam"], Some("ocaml/app/app.opam.locked")),
        (
            &["app.opam", "app.opam.locked", "lib.opam"],
            Some("ocaml/app/lib.opam.locked"),
        ),
        (&["opam.lock.json"], Some("ocaml/app/*.opam.locked")),
        (&[], Some("ocaml/app/*.opam.locked")),
    ];
    for (names, expected) in cases {
        let paths: Vec<String> = names
            .iter()
            .map(|name| format!("ocaml/app/{name}"))
            .collect();
        let files: Vec<(&str, &str)> = paths.iter().map(|path| (path.as_str(), "")).collect();
        let registry = found(OPAM_MODULE, &files);
        let set = ResolvedSet::of(registry.find("app_opam").expect("set"));
        assert_eq!(missing_opam_lock(&set).as_deref(), expected, "{names:?}");
        assert_eq!(
            check_opam_layout(&set).is_err(),
            expected.is_some(),
            "{names:?}"
        );
    }
}

#[test]
fn a_stack_lock_joins_its_set_even_when_dx_cannot_read_it() {
    let cases: [(&str, Option<&[u8]>); 3] = [
        ("missing", None),
        ("text", Some(b"packages: []\n")),
        ("not UTF-8", Some(b"\xff\xfe")),
    ];
    for (case, bytes) in cases {
        let scratch = dx_test_scratch::tempdir("dx-dependency-sets-stack-");
        let root = scratch.path();
        fs::create_dir_all(root.join("hs")).expect(case);
        if let Some(content) = bytes {
            fs::write(root.join("hs").join(STACK_LOCK), content).expect(case);
        }
        fs::write(root.join(MODULE_BAZEL), CABAL_MODULE).expect(case);
        let registry = load(root).expect(case).expect(case);
        let locks = &registry.find("hackage").expect(case).locks;
        assert_eq!(
            locks.contains(&format!("hs/{STACK_LOCK}")),
            bytes.is_some(),
            "{case}: {locks:?}"
        );
    }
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
        unread: None,
    };
    fs::write(root.join("hs/cabal.lock.json"), sidecar("0.3.21")).expect("sidecar");
    check_cabal_layout(root, &set).unwrap();
    fs::write(root.join("hs/cabal.lock.json"), sidecar("0.3.20")).expect("sidecar");
    let message = check_cabal_layout(root, &set)
        .expect_err("stale")
        .to_string();
    assert!(message.contains("safe 0.3.20"), "{message}");
    let freeze = root.join("hs/cabal.project.freeze");
    fs::write(
        &freeze,
        "constraints: any.base ==4.20.2.0,\n  any.safe =={0.3.20, 0.3.21}\n",
    )
    .expect("freeze");
    check_cabal_layout(root, &set).unwrap();
    fs::write(
        &freeze,
        "constraints: any.base ==4.20.2.0,\nany.safe ==0.3.20\n",
    )
    .expect("freeze");
    let unreadable = check_cabal_layout(root, &set)
        .expect_err("unreadable")
        .to_string();
    assert_eq!(
        unreadable,
        "invalid hs/cabal.project.freeze: cannot read the line \"any.safe ==0.3.20\" on line 2"
    );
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
    let registry = discover(&module, &|_: &str| Err(ErrorKind::NotFound.into()))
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
        unread: None,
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
    assert!(
        message.contains("run `dx update --apply perl_cpan`"),
        "{message}"
    );
}

#[test]
fn cpan_layout_accepts_a_snapshot_without_distributions() {
    let (scratch, set) = cpan_workspace("{\"packages\":[]}");
    let (_, [state_path, _]) = cpan_paths("perl");
    fs::write(
        scratch.path().join(&state_path),
        "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n",
    )
    .expect("snapshot");
    assert_eq!(check_backend_settings(scratch.path(), &set), Ok(()));
}

#[test]
fn cpan_layout_names_a_snapshot_it_cannot_read() {
    for (snapshot, reason) in [
        ("", "is not a carton snapshot of format version 1.0"),
        (
            "# carton snapshot format: version 1.0\n",
            "has no DISTRIBUTIONS",
        ),
    ] {
        let (scratch, set) = cpan_workspace("{\"packages\":[]}");
        let (_, [state_path, _]) = cpan_paths("perl");
        fs::write(scratch.path().join(&state_path), snapshot).expect("snapshot");
        let error = check_backend_settings(scratch.path(), &set).expect_err(reason);
        let message = error.to_string();
        assert!(
            message.contains(&format!("invalid {state_path}: {reason}")),
            "{message}"
        );
    }
}

#[test]
fn luarocks_locks_become_luarocks_sets() {
    let module = "luarocks = use_extension(\"@rules_dx//lua:extensions.bzl\", \"luarocks\")\nluarocks.lock(name = \"rocks\", lock = \"//lua:luarocks.lock.json\")\n";
    let registry = found(
        module,
        &[
            ("lua/.rockspec", ""),
            ("lua/app-1.0-1.rockspec", ""),
            ("lua/app.rockspec.orig", ""),
            ("lua/sub/other.rockspec", ""),
            ("lua/tool-2.0-1.rockspec", ""),
        ],
    );
    let set = registry.find("rocks").expect("set");
    assert_eq!(set.ecosystem, Ecosystem::LuaRocks);
    assert_eq!(
        set.manifests,
        ["lua/app-1.0-1.rockspec", "lua/tool-2.0-1.rockspec"]
    );
    assert_eq!(set.locks, ["lua/luarocks.lock.json"]);
    check_backend_settings(Path::new("."), &ResolvedSet::of(set)).unwrap();
    assert_eq!(Ecosystem::parse("luarocks"), Some(Ecosystem::LuaRocks));
    assert_eq!(Ecosystem::LuaRocks.advisory_family(), None);
    assert_eq!(Ecosystem::LuaRocks.supported_update(), "update");
    validate_package(Ecosystem::LuaRocks, "lua-cjson").unwrap();
}

#[test]
fn a_manifest_pattern_without_a_match_is_a_missing_file() {
    for (language, extension, pattern, file) in [
        ("bicep", "bicep", "app/*.bicep", "app/main.bicep"),
        (
            "lua",
            "luarocks",
            "app/*.rockspec",
            "app/app-1.0-1.rockspec",
        ),
        ("ocaml", "opam", "app/*.opam", "app/app.opam"),
    ] {
        let scratch = dx_test_scratch::tempdir("manifest-pattern");
        let root = scratch.path();
        let module = format!(
            "{extension} = use_extension(\"@rules_dx//{language}:extensions.bzl\", \"{extension}\")\n{extension}.lock(name = \"set\", lock = \"//app:{extension}.lock.json\")\n"
        );
        dx_test_scratch::write_file(root, MODULE_BAZEL, &module);
        let checked = || {
            let registry = load(root).expect("loads").expect("hubs");
            check_files(root, &ResolvedSet::of(&registry.sets[0]), false)
        };
        let missing = checked().expect_err(pattern);
        assert!(
            matches!(missing, DependencySetsError::MissingFile { ref path, .. } if path == pattern),
            "{missing}"
        );
        dx_test_scratch::write_file(root, file, "");
        assert_eq!(checked(), Ok(()), "{file}");
    }
}

#[test]
fn padded_archive_pub_sets_have_a_manifest_and_a_lock_on_disk() {
    let read = |rel: &str| fs::read_to_string(rel);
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
