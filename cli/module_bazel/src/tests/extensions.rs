use super::parse;
use crate::GoModFile;
use crate::LoadError;
use crate::ModuleError;
use crate::ModuleFile;
use crate::NpmLock;
use crate::UvProject;
use crate::load_with_includes;

#[test]
fn extensions_lists_literal_use_extension_calls() {
    let source = "a = use_extension(\"@a//:e.bzl\", \"ext\")\nb = use_extension(extension_bzl_file = \"//:l.bzl\", extension_name = \"l\")\nc = use_extension(F, \"c\")\n";
    let module = ModuleFile::parse(source).expect("parses");
    assert_eq!(
        module.extensions(),
        vec![("@a//:e.bzl", "ext"), ("//:l.bzl", "l")]
    );
}

#[test]
fn extension_bindings_and_use_repos_follow_the_binding() {
    let module = ModuleFile::parse(
        "rust = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\nuse_repo(rust, \"a\", \"b\")\nuse_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\nother = use_extension(\"@x//:y.bzl\", \"z\")\nuse_repo(other, \"c\")\n",
    )
    .expect("parses");
    assert_eq!(
        module.extension_bindings("@rules_rust//rust:extensions.bzl", "rust"),
        [("rust", 1)]
    );
    assert_eq!(module.use_repos("rust"), [("a", 2), ("b", 2)]);
    assert_eq!(module.use_repos("other"), [("c", 5)]);
    assert_eq!(module.use_repos("missing"), Vec::<(&str, usize)>::new());
}

#[test]
fn npm_translate_locks_follow_the_aspect_rules_js_extension() {
    let file = parse(
        "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//apps/web:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"bare\")\nfake = use_extension(\"@fake//npm:extensions.bzl\", \"npm\")\nfake.npm_translate_lock(name = \"no\")\n",
    );
    assert_eq!(
        file.npm_translate_locks().expect("locks"),
        [
            NpmLock {
                line: 2,
                name: "web",
                pnpm_lock: Some("//apps/web:pnpm-lock.yaml"),
            },
            NpmLock {
                line: 3,
                name: "bare",
                pnpm_lock: None,
            },
        ]
    );
    let computed = parse(
        "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = NAME)\n",
    );
    assert_eq!(
        computed.npm_translate_locks(),
        Err(ModuleError::ComputedHub {
            line: 2,
            tag: "npm.npm_translate_lock"
        })
    );
}

#[test]
fn uv_projects_follow_the_rules_py_extension() {
    let file = parse(
        "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.declare_hub(hub_name = \"pypi\")\nuv.project(hub_name = \"pypi\", lock = \"//a:uv.lock\", pyproject = \"//a:pyproject.toml\")\n",
    );
    assert_eq!(
        file.uv_projects().expect("projects"),
        [UvProject {
            hub_name: "pypi",
            line: 3,
            lock: "//a:uv.lock",
            pyproject: "//a:pyproject.toml",
        }]
    );
    let missing = parse(
        "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", pyproject = \"//a:pyproject.toml\")\n",
    );
    let _unused = missing.uv_projects().unwrap_err();
}

#[test]
fn uv_projects_follow_every_rules_dx_uv_extension() {
    let file = parse(
        "q = use_extension(\"@rules_dx//python:extensions.bzl\", \"quality_uv\")\nq.project(hub_name = \"tools\", lock = \"//q:uv.lock\", pyproject = \"//q:pyproject.toml\")\ng = use_extension(\"//python:extensions.bzl\", \"grpc_uv\")\ng.project(hub_name = \"grpc\", lock = \"//g:uv.lock\", pyproject = \"//g:pyproject.toml\")\n",
    );
    let hubs: Vec<&str> = file
        .uv_projects()
        .expect("projects")
        .iter()
        .map(|project| project.hub_name)
        .collect();
    assert_eq!(hubs, ["tools", "grpc"]);
}

#[test]
fn go_deps_files_follow_the_gazelle_extension() {
    let file = parse(
        "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//third_party/go:go.mod\")\ngo_deps.from_file(go_work = \"//:go.work\")\n",
    );
    assert_eq!(
        file.go_deps_files().expect("files"),
        [GoModFile {
            go_mod: "//third_party/go:go.mod",
            line: 2,
        }]
    );
}

#[test]
fn go_deps_files_follow_the_rules_dx_go_extension() {
    let file = parse(
        "go = use_extension(\"@rules_dx//go:extensions.bzl\", \"go\")\ngo.from_file(go_mod = \"//third_party/go:go.mod\")\n",
    );
    assert_eq!(
        file.go_deps_files().expect("files"),
        [GoModFile {
            go_mod: "//third_party/go:go.mod",
            line: 2,
        }]
    );
}

#[test]
fn ruby_locks_follow_the_rules_dx_and_own_ruby_extensions() {
    let file = parse(
        "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.toolchain(name = \"ruby\")\nruby.lock(name = \"gems\", lock = \"//g:ruby.lock.json\")\nruby.lock(name = \"tools\", lock = \"//t:ruby.lock.json\")\nown = use_extension(\"//ruby:extensions.bzl\", \"ruby\")\nown.lock(name = \"own\", lock = \"//o:ruby.lock.json\")\nother = use_extension(\"//x:extensions.bzl\", \"ruby\")\nother.lock(name = \"no\", lock = \"//no:ruby.lock.json\")\n",
    );
    let names: Vec<_> = file
        .ruby_locks()
        .expect("locks")
        .iter()
        .map(|lock| (lock.name, lock.lock))
        .collect();
    assert_eq!(
        names,
        [
            ("gems", "//g:ruby.lock.json"),
            ("tools", "//t:ruby.lock.json"),
            ("own", "//o:ruby.lock.json")
        ]
    );
}

#[test]
fn pub_locks_follow_the_rules_dart_rules_flutter_and_own_extensions() {
    let file = parse(
        "pub = use_extension(\"@rules_dart//dart/pub:extensions.bzl\", \"pub\")\npub.from_lock(name = \"deps\", lock = \"//dart:pubspec.lock\")\nflutter = use_extension(\"@rules_flutter//flutter:extensions.bzl\", \"flutter\")\nflutter.pub(name = \"app\", lock = \"//app:pubspec.lock\")\nflutter.toolchain(flutter_version = \"3\")\nflutter_pub = use_extension(\"@rules_flutter//flutter/pub:extensions.bzl\", \"pub\")\nflutter_pub.from_lock(name = \"ui\", lock = \"//ui:pubspec.lock\")\nother = use_extension(\"//dart:extensions.bzl\", \"pub\")\nother.from_lock(name = \"x\", lock = \"//x:pubspec.lock\")\nown_flutter = use_extension(\"@rules_dx//flutter:extensions.bzl\", \"pub\")\nown_flutter.from_lock(name = \"y\", lock = \"//y:pubspec.lock\")\nwrong = use_extension(\"@rules_flutter//flutter:extensions.bzl\", \"pub\")\nwrong.from_lock(name = \"no\", lock = \"//no:pubspec.lock\")\n",
    );
    let found: Vec<_> = file
        .pub_locks()
        .expect("locks")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(
        found,
        [
            ("deps", "//dart:pubspec.lock"),
            ("ui", "//ui:pubspec.lock"),
            ("x", "//x:pubspec.lock"),
            ("y", "//y:pubspec.lock")
        ]
    );
}

#[test]
fn hub_tags_follow_the_rules_dx_extensions() {
    let file = parse(
        "bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\ncargo = use_extension(\"@dx//rust:extensions.bzl\", \"cargo\")\ncargo.from_cargo(name = \"crates\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\nuv = use_extension(\"@dx//python:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", pyproject = \"//:pyproject.toml\", lock = \"//:uv.lock\")\nnpm = use_extension(\"@dx//javascript:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:pnpm-lock.yaml\")\npub = use_extension(\"@dx//dart:extensions.bzl\", \"pub\")\npub.from_lock(name = \"pub_deps\", lock = \"//:pubspec.lock\")\nown = use_extension(\"//rust:extensions.bzl\", \"cargo\")\nown.from_cargo(name = \"own\", cargo_toml = \"//:Cargo.toml\")\nother = use_extension(\"@rules_dx//rust:extensions.bzl\", \"cargo\")\nother.from_cargo(name = \"no\", cargo_toml = \"//:Cargo.toml\")\nrust = use_extension(\"@dx//rust:extensions.bzl\", \"crate\")\nrust.from_cargo(name = \"no\", cargo_toml = \"//:Cargo.toml\")\n",
    );
    let cargo: Vec<_> = file
        .cargo_hubs()
        .expect("hubs")
        .iter()
        .map(|hub| (hub.name, hub.cargo_lock))
        .collect();
    assert_eq!(cargo, [("crates", Some("//:Cargo.lock")), ("own", None)]);
    let uv: Vec<_> = file
        .uv_projects()
        .expect("projects")
        .iter()
        .map(|project| (project.hub_name, project.lock))
        .collect();
    assert_eq!(uv, [("pypi", "//:uv.lock")]);
    let npm: Vec<_> = file
        .npm_translate_locks()
        .expect("locks")
        .iter()
        .map(|lock| (lock.name, lock.pnpm_lock))
        .collect();
    assert_eq!(npm, [("npm", Some("//:pnpm-lock.yaml"))]);
    let pub_locks: Vec<_> = file
        .pub_locks()
        .expect("locks")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(pub_locks, [("pub_deps", "//:pubspec.lock")]);
}

#[test]
fn julia_manifests_follow_the_rules_julia_pkg_extension() {
    let file = parse(
        "pkg = use_extension(\"@rules_julia//julia/pkg:extensions.bzl\", \"pkg\")\npkg.from_manifest(name = \"deps\", lockfile = \"//julia:Manifest.bazel.json\")\npkg.pkg_annotation(dep = \"X\")\nother = use_extension(\"//julia:extensions.bzl\", \"pkg\")\nother.from_manifest(name = \"x\", lockfile = \"//x:Manifest.bazel.json\")\n",
    );
    let found: Vec<_> = file
        .julia_manifests()
        .expect("manifests")
        .iter()
        .map(|entry| (entry.name, entry.lockfile))
        .collect();
    assert_eq!(found, [("deps", "//julia:Manifest.bazel.json")]);
}

#[test]
fn composer_locks_follow_the_rules_dx_extension() {
    let file = parse(
        "composer = use_extension(\"@rules_dx//php:extensions.bzl\", \"composer\")\ncomposer.lock(name = \"vendor\", lock = \"//php:composer.lock.json\")\nother = use_extension(\"//php:extensions.bzl\", \"composer\")\nother.lock(name = \"x\", lock = \"//x:composer.lock.json\")\n",
    );
    let found: Vec<_> = file
        .composer_locks()
        .expect("locks")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(found, [("vendor", "//php:composer.lock.json")]);
}

#[test]
fn fpm_locks_follow_the_rules_dx_extension() {
    let file = parse(
        "fpm = use_extension(\"@rules_dx//fortran:extensions.bzl\", \"fpm\")\nfpm.lock(name = \"fpm_deps\", lock = \"//f:fpm.lock\")\nother = use_extension(\"//f:repos.bzl\", \"fpm\")\nother.lock(name = \"x\", lock = \"//x:fpm.lock\")\n",
    );
    let found: Vec<_> = file
        .fpm_locks()
        .expect("locks")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(found, [("fpm_deps", "//f:fpm.lock")]);
}

#[test]
fn luarocks_locks_follow_the_rules_dx_extension() {
    let file = parse(
        "luarocks = use_extension(\"@rules_dx//lua:extensions.bzl\", \"luarocks\")\nluarocks.lock(name = \"rocks\", lock = \"//lua:luarocks.lock.json\")\nother = use_extension(\"//lua:extensions.bzl\", \"luarocks\")\nother.lock(name = \"x\", lock = \"//x:luarocks.lock.json\")\n",
    );
    let found: Vec<_> = file
        .luarocks_locks()
        .expect("locks")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(found, [("rocks", "//lua:luarocks.lock.json")]);
}

#[test]
fn swiftpm_locks_follow_the_rules_dx_extension() {
    let file = parse(
        "swiftpm = use_extension(\"@rules_dx//swift:extensions.bzl\", \"swiftpm\")\nswiftpm.lock(name = \"swiftpm\", lock = \"//app:swiftpm.lock.json\")\nown = use_extension(\"//swift:extensions.bzl\", \"swiftpm\")\nown.lock(name = \"own\", lock = \"//y:swiftpm.lock.json\")\nother = use_extension(\"//x:extensions.bzl\", \"swiftpm\")\nother.lock(name = \"z\", lock = \"//z:l.json\")\n",
    );
    let found: Vec<_> = file
        .swiftpm_locks()
        .expect("locks")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(
        found,
        [
            ("swiftpm", "//app:swiftpm.lock.json"),
            ("own", "//y:swiftpm.lock.json")
        ]
    );
}

#[test]
fn cpan_installs_follow_the_rules_dx_extension() {
    let file = parse(
        "cpan = use_extension(\"@rules_dx//perl:extensions.bzl\", \"cpan\")\ncpan.lock(name = \"tools\", lock = \"//perl:cpan.lock.json\")\nother = use_extension(\"//perl:extensions.bzl\", \"cpan\")\nother.lock(name = \"dev\", lock = \"//x:l.json\")\nold = use_extension(\"@rules_perl//perl/cpan:extensions.bzl\", \"cpan\")\nold.install(name = \"gone\", lock = \"//y:l.json\")\n",
    );
    let found: Vec<_> = file
        .cpan_installs()
        .expect("installs")
        .iter()
        .map(|install| (install.name, install.lock))
        .collect();
    assert_eq!(
        found,
        [("tools", "//perl:cpan.lock.json"), ("dev", "//x:l.json"),]
    );
}

#[test]
fn opam_packages_follow_the_ocaml_extension() {
    let file = parse(
        "opam = use_extension(\"//ocaml:extensions.bzl\", \"opam\")\nopam.lock(name = \"app\", lock = \"//app:app.opam.locked\")\nopam.annotation(package = \"x\", build_file = \"//x:BUILD\")\n",
    );
    let found: Vec<_> = file
        .opam_packages()
        .expect("packages")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(found, [("app", "//app:app.opam.locked")]);
}

#[test]
fn haskell_packages_follow_the_haskell_extension() {
    let file = parse(
        "cabal = use_extension(\"//haskell:extensions.bzl\", \"cabal\")\ncabal.lock(name = \"hackage\", lock = \"//app:cabal.lock.json\")\n",
    );
    let found: Vec<_> = file
        .haskell_packages()
        .expect("packages")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(found, [("hackage", "//app:cabal.lock.json")]);
}

#[test]
fn ansible_and_bicep_tags_follow_their_extensions() {
    let file = parse(
        "ansible = use_extension(\"//ansible:extensions.bzl\", \"ansible\")\nansible.lock(name = \"cols\", lock = \"//app:lock.json\")\nbicep = use_extension(\"//bicep:extensions.bzl\", \"bicep\")\nbicep.lock(name = \"bicep\", lock = \"//infra:bicep.lock.json\")\n",
    );
    let collections: Vec<_> = file
        .ansible_collections()
        .expect("collections")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(collections, [("cols", "//app:lock.json")]);
    let locks: Vec<_> = file
        .bicep_locks()
        .expect("locks")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(locks, [("bicep", "//infra:bicep.lock.json")]);
}

#[test]
fn nuget_locks_are_the_nuget_extension_lock_tags() {
    let file = parse(
        "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"nuget\", lock = \"//third_party/dotnet:nuget.lock.json\")\n",
    );
    let locks: Vec<_> = file
        .nuget_locks()
        .expect("locks")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(locks, [("nuget", "//third_party/dotnet:nuget.lock.json")]);
}

#[test]
fn build_files_parse_with_load_statements() {
    let text = "load(\"@rules_perl//perl/cpan:cpan_compiler.bzl\", \"cpan_compiler\")\ncpan_compiler(name = \"compiler\", lockfile = \"l.json\")\n";
    let _unused = ModuleFile::parse(text).unwrap_err();
    let file = ModuleFile::parse_build(text).expect("parses");
    let call = file.calls_named("cpan_compiler").next().expect("call");
    assert_eq!(call.str("name"), Some("compiler"));
}

#[test]
fn mix_locks_follow_the_elixir_mix_tag() {
    let file = parse(
        "hex = use_extension(\"//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"deps\", lock = \"//app:hex.lock.json\")\nother = use_extension(\"//other:repos.bzl\", \"elixir\")\nother.mix(name = \"x\", lock = \"//x:mix.lock\")\n",
    );
    let found: Vec<_> = file
        .mix_locks()
        .expect("locks")
        .iter()
        .map(|entry| (entry.name, entry.lock))
        .collect();
    assert_eq!(found, [("deps", "//app:hex.lock.json")]);
}

#[test]
fn a_read_failure_keeps_the_callbacks_error_type() {
    let read = |label: &str| -> Result<String, u32> {
        assert_eq!(label, "//:a.MODULE.bazel");
        Err(7)
    };
    let error = load_with_includes("include(\"//:a.MODULE.bazel\")\n", &read).expect_err("fails");
    assert_eq!(error, LoadError::Read(7));
    assert_eq!(error.into_error(|_| 0), 7);
}

#[test]
fn a_parse_failure_is_a_parse_variant() {
    let read = |_: &str| -> Result<String, u32> { Ok(String::new()) };
    let error = load_with_includes("bazel_dep(", &read).expect_err("fails");
    assert!(matches!(error, LoadError::Parse(_)), "{error:?}");
    assert_eq!(error.into_error(|_| 9), 9);
}

#[test]
fn julia_manifests_follow_the_rules_dx_julia_extension() {
    let file = parse(
        "julia = use_extension(\"@rules_dx//julia:extensions.bzl\", \"julia\")\njulia.from_manifest(name = \"deps\", lockfile = \"//julia:Manifest.bazel.json\")\n",
    );
    let found: Vec<_> = file
        .julia_manifests()
        .expect("manifests")
        .iter()
        .map(|entry| (entry.name, entry.lockfile))
        .collect();
    assert_eq!(found, [("deps", "//julia:Manifest.bazel.json")]);
}
