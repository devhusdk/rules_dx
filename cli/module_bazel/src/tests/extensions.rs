use super::parse;
use crate::ExtensionImports;
use crate::GoModFile;
use crate::GoRepoName;
use crate::LoadError;
use crate::ModuleError;
use crate::ModuleFile;
use crate::NpmLock;
use crate::RepoImport;
use crate::UvProject;
use crate::load_with_includes;

type LockCase = (
    fn(&ModuleFile) -> Vec<(&str, &str)>,
    &'static str,
    &'static [(&'static str, &'static str)],
);

fn pairs<'life_a, T>(
    found: Result<Vec<T>, ModuleError>,
    pair: fn(&T) -> (&'life_a str, &'life_a str),
) -> Vec<(&'life_a str, &'life_a str)> {
    found.expect("tags").iter().map(pair).collect()
}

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
fn extension_bindings_and_repo_imports_follow_the_binding() {
    let module = ModuleFile::parse(
        "rust = use_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\nuse_repo(rust, \"a\", renamed = \"b\")\nuse_extension(\"@rules_rust//rust:extensions.bzl\", \"rust\")\nother = use_extension(\"@x//:y.bzl\", \"z\")\nuse_repo(other, \"c\")\n",
    )
    .expect("parses");
    assert_eq!(
        module.extension_bindings("@rules_rust//rust:extensions.bzl", "rust"),
        [("rust", 1)]
    );
    let import = |alias: &str, repo: &str| RepoImport {
        alias: alias.to_owned(),
        repo: repo.to_owned(),
    };
    assert_eq!(
        module.repo_imports("rust"),
        [import("a", "a"), import("renamed", "b")]
    );
    assert_eq!(module.repo_imports("other"), [import("c", "c")]);
    assert_eq!(module.repo_imports("missing"), []);
}

#[test]
fn every_use_of_an_extension_that_is_no_plain_tag_call_is_found() {
    let labels = ["@a//:e.bzl".to_owned(), "//:e.bzl".to_owned()];
    let bound = "x = use_extension(\"@a//:e.bzl\", \"ext\")\n";
    for (source, want) in [
        (
            format!("{bound}x.tag(a = [\"b\"])\nuse_repo(x, \"r\")\n"),
            None,
        ),
        (
            format!("{bound}override_repo(x, r = \"q\")\ninject_repo(x, \"q\")\n"),
            None,
        ),
        (
            "x = use_extension(\"//:e.bzl\", \"ext\")\nx.tag()\n".to_owned(),
            None,
        ),
        (
            "use_extension(\"@a//:e.bzl\", \"other\").tag()\n".to_owned(),
            None,
        ),
        (
            "y = use_extension(\"@b//:e.bzl\", \"ext\")\nz = y\n".to_owned(),
            None,
        ),
        (
            "use_extension(\"@a//:e.bzl\", \"ext\").tag()\n".to_owned(),
            Some(1),
        ),
        (
            format!("{bound}\n[x.tag(a = i) for i in [\"b\"]]\n"),
            Some(3),
        ),
        (format!("{bound}y = x\n"), Some(2)),
        (format!("{bound}y = x.tag\n"), Some(2)),
        (format!("{bound}x.tag(a = str(x))\n"), Some(2)),
        (
            "F = \"@a//:\" + \"e.bzl\"\nx = use_extension(F, \"ext\")\n".to_owned(),
            Some(2),
        ),
        (
            "N = \"e\" + \"xt\"\nx = use_extension(\"@a//:e.bzl\", N)\n".to_owned(),
            Some(2),
        ),
    ] {
        let module = ModuleFile::parse(&source).expect("parses");
        assert_eq!(
            module.unread_extension_use(&labels, "ext"),
            Ok(want),
            "{source}"
        );
    }
}

#[test]
fn lock_tags_follow_their_extensions() {
    let cases: [LockCase; 18] = [
        (
            |file| pairs(file.ansible_collections(), |entry| (entry.name, entry.lock)),
            r#"ansible = use_extension("//ansible:extensions.bzl", "ansible")
ansible.lock(name = "cols", lock = "//app:lock.json")
"#,
            &[("cols", "//app:lock.json")],
        ),
        (
            |file| pairs(file.bicep_locks(), |entry| (entry.name, entry.lock)),
            r#"bicep = use_extension("//bicep:extensions.bzl", "bicep")
bicep.lock(name = "bicep", lock = "//infra:bicep.lock.json")
"#,
            &[("bicep", "//infra:bicep.lock.json")],
        ),
        (
            |file| pairs(file.apt_locks(), |entry| (entry.name, entry.lock)),
            r#"apt = use_extension("@bazel_linux_packages//apt:extensions.bzl", "apt")
apt.ubuntu(name = "sysroot", lockfile = "//sys:ubuntu.lock.json")
apt.ubuntu(name = "unlocked")
apt.debian(name = "other", lockfile = "//sys:debian.lock.json")
"#,
            &[("sysroot", "//sys:ubuntu.lock.json")],
        ),
        (
            |file| pairs(file.terraform_locks(), |entry| (entry.name, entry.lock)),
            r#"terraform = use_extension("@rules_dx//terraform:extensions.bzl", "terraform")
terraform.lock(name = "providers", lock = "//infra:terraform.lock.json")
own = use_extension("//terraform:extensions.bzl", "terraform")
own.lock(name = "own", lock = "//x:terraform.lock.json")
"#,
            &[
                ("providers", "//infra:terraform.lock.json"),
                ("own", "//x:terraform.lock.json"),
            ],
        ),
        (
            |file| pairs(file.composer_locks(), |entry| (entry.name, entry.lock)),
            r#"composer = use_extension("@rules_dx//php:extensions.bzl", "composer")
composer.lock(name = "vendor", lock = "//php:composer.lock.json")
own = use_extension("//php:extensions.bzl", "composer")
own.lock(name = "own", lock = "//x:composer.lock.json")
other = use_extension("//php:repos.bzl", "composer")
other.lock(name = "x", lock = "//y:composer.lock.json")
"#,
            &[
                ("vendor", "//php:composer.lock.json"),
                ("own", "//x:composer.lock.json"),
            ],
        ),
        (
            |file| pairs(file.cpan_installs(), |entry| (entry.name, entry.lock)),
            r#"cpan = use_extension("@rules_dx//perl:extensions.bzl", "cpan")
cpan.lock(name = "tools", lock = "//perl:cpan.lock.json")
other = use_extension("//perl:extensions.bzl", "cpan")
other.lock(name = "dev", lock = "//x:l.json")
old = use_extension("@rules_perl//perl/cpan:extensions.bzl", "cpan")
old.install(name = "gone", lock = "//y:l.json")
"#,
            &[("tools", "//perl:cpan.lock.json"), ("dev", "//x:l.json")],
        ),
        (
            |file| pairs(file.fpm_locks(), |entry| (entry.name, entry.lock)),
            r#"fpm = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")
fpm.lock(name = "fpm_deps", lock = "//f:fpm.lock")
other = use_extension("//f:repos.bzl", "fpm")
other.lock(name = "x", lock = "//x:fpm.lock")
"#,
            &[("fpm_deps", "//f:fpm.lock")],
        ),
        (
            |file| pairs(file.haskell_packages(), |entry| (entry.name, entry.lock)),
            r#"cabal = use_extension("//haskell:extensions.bzl", "cabal")
cabal.lock(name = "hackage", lock = "//app:cabal.lock.json")
"#,
            &[("hackage", "//app:cabal.lock.json")],
        ),
        (
            |file| pairs(file.julia_manifests(), |entry| (entry.name, entry.lockfile)),
            r#"julia_pkg = use_extension("@rules_dx//julia:extensions.bzl", "julia_pkg")
julia_pkg.from_manifest(name = "deps", lockfile = "//julia:Manifest.bazel.json")
"#,
            &[("deps", "//julia:Manifest.bazel.json")],
        ),
        (
            |file| pairs(file.julia_manifests(), |entry| (entry.name, entry.lockfile)),
            r#"pkg = use_extension("@rules_julia//julia/pkg:extensions.bzl", "pkg")
pkg.from_manifest(name = "deps", lockfile = "//julia:Manifest.bazel.json")
pkg.pkg_annotation(dep = "X")
other = use_extension("//julia:extensions.bzl", "pkg")
other.from_manifest(name = "x", lockfile = "//x:Manifest.bazel.json")
"#,
            &[("deps", "//julia:Manifest.bazel.json")],
        ),
        (
            |file| pairs(file.luarocks_locks(), |entry| (entry.name, entry.lock)),
            r#"luarocks = use_extension("@rules_dx//lua:extensions.bzl", "luarocks")
luarocks.lock(name = "rocks", lock = "//lua:luarocks.lock.json")
own = use_extension("//lua:extensions.bzl", "luarocks")
own.lock(name = "app", lock = "//app:luarocks.lock.json")
other = use_extension("//x:repos.bzl", "luarocks")
other.lock(name = "x", lock = "//x:luarocks.lock.json")
"#,
            &[
                ("rocks", "//lua:luarocks.lock.json"),
                ("app", "//app:luarocks.lock.json"),
            ],
        ),
        (
            |file| pairs(file.powershell_locks(), |entry| (entry.name, entry.lock)),
            r#"powershell = use_extension("@rules_dx//powershell:extensions.bzl", "powershell")
powershell.lock(name = "gallery", lock = "//ps:powershell.lock.json")
own = use_extension("//powershell:extensions.bzl", "powershell")
own.lock(name = "app", lock = "//app:powershell.lock.json")
other = use_extension("//x:repos.bzl", "powershell")
other.lock(name = "x", lock = "//x:powershell.lock.json")
"#,
            &[
                ("gallery", "//ps:powershell.lock.json"),
                ("app", "//app:powershell.lock.json"),
            ],
        ),
        (
            |file| pairs(file.mix_locks(), |entry| (entry.name, entry.lock)),
            r#"hex = use_extension("//elixir:extensions.bzl", "hex")
hex.lock(name = "deps", lock = "//app:hex.lock.json")
other = use_extension("//other:repos.bzl", "elixir")
other.mix(name = "x", lock = "//x:mix.lock")
"#,
            &[("deps", "//app:hex.lock.json")],
        ),
        (
            |file| pairs(file.nuget_locks(), |entry| (entry.name, entry.lock)),
            r#"nuget = use_extension("//csharp:extensions.bzl", "nuget")
nuget.lock(name = "nuget", lock = "//third_party/dotnet:nuget.lock.json")
"#,
            &[("nuget", "//third_party/dotnet:nuget.lock.json")],
        ),
        (
            |file| pairs(file.opam_packages(), |entry| (entry.name, entry.lock)),
            r#"opam = use_extension("//ocaml:extensions.bzl", "opam")
opam.lock(name = "app", lock = "//app:app.opam.locked")
opam.annotation(package = "x", build_file = "//x:BUILD")
"#,
            &[("app", "//app:app.opam.locked")],
        ),
        (
            |file| pairs(file.pub_locks(), |entry| (entry.name, entry.lock)),
            r#"pub = use_extension("@rules_dart//dart/pub:extensions.bzl", "pub")
pub.from_lock(name = "deps", lock = "//dart:pubspec.lock")
flutter = use_extension("@rules_flutter//flutter:extensions.bzl", "flutter")
flutter.pub(name = "app", lock = "//app:pubspec.lock")
flutter.toolchain(flutter_version = "3")
flutter_pub = use_extension("@rules_flutter//flutter/pub:extensions.bzl", "pub")
flutter_pub.from_lock(name = "ui", lock = "//ui:pubspec.lock")
other = use_extension("//dart:extensions.bzl", "pub")
other.from_lock(name = "x", lock = "//x:pubspec.lock")
own_flutter = use_extension("@rules_dx//flutter:extensions.bzl", "pub")
own_flutter.from_lock(name = "y", lock = "//y:pubspec.lock")
wrong = use_extension("@rules_flutter//flutter:extensions.bzl", "pub")
wrong.from_lock(name = "no", lock = "//no:pubspec.lock")
tools = use_extension("//dart/private/tools:extensions.bzl", "tool_pub")
tools.from_lock(name = "z", lock = "//z:pubspec.lock")
"#,
            &[
                ("deps", "//dart:pubspec.lock"),
                ("ui", "//ui:pubspec.lock"),
                ("x", "//x:pubspec.lock"),
                ("y", "//y:pubspec.lock"),
                ("z", "//z:pubspec.lock"),
            ],
        ),
        (
            |file| pairs(file.ruby_locks(), |entry| (entry.name, entry.lock)),
            r#"ruby = use_extension("@rules_dx//ruby:extensions.bzl", "ruby")
ruby.lock(name = "gems", lock = "//g:ruby.lock.json")
ruby.lock(name = "tools", lock = "//t:ruby.lock.json")
own = use_extension("//ruby:extensions.bzl", "ruby")
own.lock(name = "own", lock = "//o:ruby.lock.json")
other = use_extension("//x:extensions.bzl", "ruby")
other.lock(name = "no", lock = "//no:ruby.lock.json")
"#,
            &[
                ("gems", "//g:ruby.lock.json"),
                ("tools", "//t:ruby.lock.json"),
                ("own", "//o:ruby.lock.json"),
            ],
        ),
        (
            |file| pairs(file.swiftpm_locks(), |entry| (entry.name, entry.lock)),
            r#"swiftpm = use_extension("@rules_dx//swift:extensions.bzl", "swiftpm")
swiftpm.lock(name = "swiftpm", lock = "//app:swiftpm.lock.json")
own = use_extension("//swift:extensions.bzl", "swiftpm")
own.lock(name = "own", lock = "//y:swiftpm.lock.json")
other = use_extension("//x:extensions.bzl", "swiftpm")
other.lock(name = "z", lock = "//z:l.json")
"#,
            &[
                ("swiftpm", "//app:swiftpm.lock.json"),
                ("own", "//y:swiftpm.lock.json"),
            ],
        ),
    ];
    for (read, source, expected) in cases {
        assert_eq!(read(&parse(source)), expected, "{source}");
    }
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
        "q = use_extension(\"@rules_dx//python/private:extensions.bzl\", \"quality_uv\")\nq.project(hub_name = \"tools\", lock = \"//q:uv.lock\", pyproject = \"//q:pyproject.toml\")\ng = use_extension(\"//python/private:extensions.bzl\", \"grpc_uv\")\ng.project(hub_name = \"grpc\", lock = \"//g:uv.lock\", pyproject = \"//g:pyproject.toml\")\n",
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
fn go_deps_files_follow_the_gazelle_and_rules_dx_extensions() {
    for source in [
        r#"go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//third_party/go:go.mod")
go_deps.from_file(go_work = "//:go.work")
"#,
        r#"go_deps = use_extension("@rules_dx//go:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//third_party/go:go.mod")
"#,
    ] {
        assert_eq!(
            parse(source).go_deps_files().expect("files"),
            [GoModFile {
                go_mod: "//third_party/go:go.mod",
                isolated: None,
                line: 2,
            }],
            "{source}"
        );
    }
}

#[test]
fn go_work_files_name_the_isolated_use_that_reads_them() {
    let file = parse(
        r#"go_deps = use_extension("@rules_dx//go:extensions.bzl", "go_deps")
go_deps.from_file(go_work = "//:go.work")
svc = use_extension("@rules_dx//go:extensions.bzl", "go_deps", isolate = True)
svc.from_file(go_work = "//svc:go.work")
"#,
    );
    let files = file.go_work_files().expect("files");
    assert_eq!(
        files
            .iter()
            .map(|entry| (entry.go_work, entry.isolated, entry.line))
            .collect::<Vec<_>>(),
        [("//:go.work", None, 2), ("//svc:go.work", Some("svc"), 4)]
    );
    let computed = parse(
        "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_work = WORK)\n",
    );
    let error = computed.go_work_files().expect_err("a computed go_work");
    assert_eq!(error.line(), Some(2));
}

#[test]
fn go_deps_env_reads_set_and_inherited_names_and_refuses_computed_ones() {
    let extension = "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n";
    let file = parse(&format!(
        "{extension}go_deps.config(go_env = {{\"GOPROXY\": \"direct\"}}, go_env_inherit = [\"GOPRIVATE\"])\nother.config(go_env = {{\"A\": \"b\"}})\n"
    ));
    assert_eq!(
        file.go_deps_env().expect("literal"),
        [("GOPROXY", Some("direct")), ("GOPRIVATE", None)]
    );
    for computed in [
        "go_env = OWN",
        "go_env = {\"GOPRIVATE\": OWN}",
        "go_env = {OWN: \"a\"}",
        "go_env_inherit = OWN",
        "**OWN",
    ] {
        let read = parse(&format!("{extension}go_deps.config({computed})\n"));
        assert_eq!(
            read.go_deps_env(),
            Err(ModuleError::ComputedHub {
                line: 2,
                tag: "go_deps.config",
            }),
            "{computed}"
        );
    }
}

#[test]
fn names_of_repositories_beside_a_lock_file_are_read_and_computed_ones_refused() {
    let go = "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n";
    let file = parse(&format!(
        "{go}go_deps.module_override(path = \"a.com/b\", repo_name = \"b\")\ngo_deps.module_override(path = \"a.com/c\")\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_import(name = \"left\", package = \"left-pad\", version = \"1.3.0\")\n"
    ));
    assert_eq!(
        file.go_deps_repo_names(),
        Ok(vec![GoRepoName {
            isolated: None,
            name: "b",
            path: "a.com/b",
        }])
    );
    assert_eq!(file.npm_imports(), Ok(vec!["left"]));
    let computed = parse(&format!(
        "{go}go_deps.module_override(path = OWN, repo_name = \"b\")\n"
    ));
    assert_eq!(
        computed.go_deps_repo_names(),
        Err(ModuleError::ComputedHub {
            line: 2,
            tag: "go_deps.module_override",
        })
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
fn build_files_parse_with_load_statements() {
    let text = "load(\"@rules_perl//perl/cpan:cpan_compiler.bzl\", \"cpan_compiler\")\ncpan_compiler(name = \"compiler\", lockfile = \"l.json\")\n";
    let _unused = ModuleFile::parse(text).unwrap_err();
    let file = ModuleFile::parse_build(text).expect("parses");
    let call = file.calls_named("cpan_compiler").next().expect("call");
    assert_eq!(call.str("name"), Some("compiler"));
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
fn isolated_extensions_of_two_files_keep_their_own_imports() {
    let file = |repo: &str| {
        parse(&format!(
            "go = use_extension(\"//go:extensions.bzl\", \"go_deps\", isolate = True)\ngo.from_file(go_mod = \"//{repo}:go.mod\")\nuse_repo(go, \"{repo}\")\n"
        ))
    };
    let (app, svc) = (file("app"), file("svc"));
    let imports = ExtensionImports::of([&app, &svc]);
    assert_eq!(imports.of_tag(&app, 2), [RepoImport::unrenamed("app")]);
    assert_eq!(imports.of_tag(&svc, 2), [RepoImport::unrenamed("svc")]);
}

#[test]
fn extension_imports_join_every_binding_file_and_spelling() {
    let root = parse(
        "npm = use_extension(\"//js:extensions.bzl\", \"npm\")\nnpm.lock(name = \"a\")\nuse_repo(npm, \"a\", web = \"b\")\nother = use_extension(\"//other:extensions.bzl\", \"npm\")\nother.lock(name = \"c\")\nuse_repo(other, \"c\")\n",
    );
    let included = parse(
        "npm_dev = use_extension(\"//js:extensions.bzl\", \"npm\", dev_dependency = True)\nnpm_dev.lock(name = \"d\")\nuse_repo(npm_dev, **{\"dev.js\": \"d\"})\n",
    );
    let imports = ExtensionImports::of([&root, &included]);
    let pairs = |file: &ModuleFile, line: usize| -> Vec<(String, String)> {
        imports
            .of_tag(file, line)
            .iter()
            .map(|import| (import.alias.clone(), import.repo.clone()))
            .collect()
    };
    let owned = |expected: &[(&str, &str)]| -> Vec<(String, String)> {
        expected
            .iter()
            .map(|entry| (entry.0.to_owned(), entry.1.to_owned()))
            .collect()
    };
    let npm = owned(&[("a", "a"), ("web", "b"), ("dev.js", "d")]);
    assert_eq!(pairs(&root, 2), npm);
    assert_eq!(pairs(&included, 2), npm);
    assert_eq!(pairs(&root, 5), owned(&[("c", "c")]));
}

#[test]
fn an_isolated_use_keeps_its_own_tags_and_repositories() {
    let go = |binding: &str, isolate: &str| {
        format!(
            "{binding} = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\"{isolate})\n{binding}.from_file(go_mod = \"//{binding}:go.mod\")\n{binding}.module(path = \"a.com/b\", version = \"v1.0.0\")\n{binding}.module_override(path = \"a.com/b\", repo_name = \"b\")\nuse_repo({binding}, {binding}_b = \"b\")\n"
        )
    };
    let file = parse(&format!(
        "{}{}{}",
        go("go", ", isolate = False"),
        go("app", ", isolate = True"),
        go("svc", ", isolate = True")
    ));
    let uses = [None, Some("app"), Some("svc")];
    assert_eq!(
        file.go_deps_files()
            .expect("files")
            .iter()
            .map(|entry| (entry.go_mod, entry.isolated))
            .collect::<Vec<_>>(),
        [
            ("//go:go.mod", uses[0]),
            ("//app:go.mod", uses[1]),
            ("//svc:go.mod", uses[2]),
        ]
    );
    let names = file.go_deps_repo_names().expect("names");
    assert_eq!(
        names.iter().map(|name| name.isolated).collect::<Vec<_>>(),
        uses
    );
    let imports = ExtensionImports::of([&file]);
    for (line, alias) in [(2, "go_b"), (7, "app_b"), (12, "svc_b")] {
        assert_eq!(
            imports.of_tag(&file, line),
            [RepoImport {
                alias: alias.to_owned(),
                repo: "b".to_owned(),
            }]
        );
    }
}
