use super::*;
use core::cell::RefCell;
use dx_adopt::dependency_sets::discover;
use dx_plan::resolve::QueryResult;
use dx_test_scratch::{TempDir, tempdir, write_file};
use dx_testing::cli::{graph_rule, graph_stdout, strings};
use std::{fs, io};

struct Bazel {
    argv: RefCell<Vec<Vec<String>>>,
    graph: QueryResult,
    mapping: QueryResult,
}

fn answer(code: i32, stdout: &str, stderr: &str) -> QueryResult {
    QueryResult {
        code: Some(code),
        stderr: stderr.as_bytes().to_vec(),
        stdout: stdout.as_bytes().to_vec(),
    }
}

impl QueryRunner for Bazel {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.argv.borrow_mut().push(argv.to_vec());
        let is_mapping = argv.iter().any(|arg| arg == "dump_repo_mapping");
        Ok(if is_mapping {
            self.mapping.clone()
        } else {
            self.graph.clone()
        })
    }
}

struct Workspace {
    registry: Registry,
    workspace: TempDir,
}

const GO_MOD: &str = "module example.com/m\n\ngo 1.22\n\nrequire (\n\tgithub.com/pkg/errors v0.9.1\n\tgithub.com/Azure/go-autorest v1.2.0\n\tgolang.org/x/net v0.65.0\n\tgolang.org/x/text v0.20.0 // indirect\n\tgoogle.golang.org/grpc v1.79.0\n)\n\nreplace golang.org/x/text => golang.org/x/text v0.21.0\n";

fn app_server() -> ResolvedScope {
    let targets = strings(&["//app:server"]);
    ResolvedScope {
        excluded: Vec::new(),
        kept: Vec::new(),
        scope: dx_process::Scope::Labels(targets.clone()),
        targets,
    }
}

fn repo(module: &str) -> Workspace {
    let workspace = tempdir("dx-lock-files-");
    write_file(workspace.path(), "MODULE.bazel", module);
    write_file(workspace.path(), "go/go.mod", GO_MOD);
    let registry = discover(module, &|_: &str| Err(io::ErrorKind::NotFound.into()))
        .expect("module loads")
        .unwrap_or(Registry { sets: Vec::new() });
    Workspace {
        registry,
        workspace,
    }
}

fn bazel(inputs: &[&str], mapping: &[(&str, &str)]) -> Bazel {
    let entries: serde_json::Map<String, serde_json::Value> = mapping
        .iter()
        .map(|entry| (entry.0.to_owned(), serde_json::json!(entry.1)))
        .collect();
    Bazel {
        argv: RefCell::new(Vec::new()),
        graph: answer(
            0,
            &graph_stdout(&[
                graph_rule("//app:server", &["//app:lib"], &[]),
                graph_rule("//app:lib", inputs, &[]),
            ]),
            "",
        ),
        mapping: answer(0, &serde_json::json!(entries).to_string(), ""),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Seen {
    unlocked: Vec<String>,
    unmapped: Vec<String>,
    used: Vec<(String, String)>,
}

fn seen(module: &str, inputs: &[&str], mapping: &[(&str, &str)]) -> Seen {
    let repo = repo(module);
    let found = lock_files(
        repo.workspace.path(),
        &bazel(inputs, mapping),
        &[],
        &repo.registry,
        &app_server(),
    )
    .expect("lock files");
    Seen {
        unlocked: found
            .unlocked
            .into_iter()
            .map(|unlocked| unlocked.repository)
            .collect(),
        unmapped: found
            .unmapped
            .into_iter()
            .map(|set| set.name.clone())
            .collect(),
        used: found
            .used
            .into_iter()
            .map(|used| (used.set.name.clone(), used.target))
            .collect(),
    }
}

fn uses(names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| ((*name).to_owned(), "//app:lib".to_owned()))
        .collect()
}

struct Hub {
    canonical: &'static str,
    ecosystem: Ecosystem,
    input: &'static str,
    module: &'static str,
    repo: &'static str,
    set: &'static str,
}

const fn hub(
    ecosystem: Ecosystem,
    module: &'static str,
    set: &'static str,
    [repo, canonical, input]: [&'static str; 3],
) -> Hub {
    Hub {
        canonical,
        ecosystem,
        input,
        module,
        repo,
        set,
    }
}

const HUBS: &[Hub] = &[
    hub(
        Ecosystem::Ansible,
        r#"x = use_extension("@rules_dx//ansible:extensions.bzl", "ansible")
x.lock(name = "cols", lock = "//play:ansible.lock.json")"#,
        "cols",
        ["cols", "rules_dx++ansible+cols", "@cols//:collections"],
    ),
    hub(
        Ecosystem::Bicep,
        r#"x = use_extension("@rules_dx//bicep:extensions.bzl", "bicep")
x.lock(name = "bicep", lock = "//infra:bicep.lock.json")"#,
        "bicep",
        [
            "bicep",
            "rules_dx++bicep+bicep",
            "@bicep//mcr.microsoft.com/bicep/avm/res/network:network",
        ],
    ),
    hub(
        Ecosystem::Cabal,
        r#"x = use_extension("@rules_dx//haskell:extensions.bzl", "cabal")
x.lock(name = "hackage", lock = "//hs:cabal.lock.json")"#,
        "hackage",
        ["hackage", "rules_dx++cabal+hackage", "@hackage//:text"],
    ),
    hub(
        Ecosystem::Cargo,
        r#"bazel_dep(name = "rules_rs", version = "0.2.6")
x = use_extension("@rules_rs//rs:extensions.bzl", "crate")
x.from_cargo(name = "crates", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")"#,
        "crates",
        [
            "crates",
            "rules_rs++crate+crates",
            "@@rules_rs++crate+crates__serde-1.0.0//:serde",
        ],
    ),
    hub(
        Ecosystem::Composer,
        r#"x = use_extension("@rules_dx//php:extensions.bzl", "composer")
x.lock(name = "vendor", lock = "//php:composer.lock.json")"#,
        "vendor",
        ["vendor", "rules_dx++composer+vendor", "@vendor//:monolog"],
    ),
    hub(
        Ecosystem::Cpan,
        r#"x = use_extension("@rules_dx//perl:extensions.bzl", "cpan")
x.lock(name = "cpan", lock = "//perl:cpan.lock.json")"#,
        "cpan",
        ["cpan", "rules_dx++cpan+cpan", "@cpan//:Moo"],
    ),
    hub(
        Ecosystem::Dub,
        r#"x = use_extension("@rules_dx//d:extensions.bzl", "dub")
x.lock(name = "dub_deps", lock = "//d:dub.lock.json")"#,
        "dub_deps",
        ["dub_deps", "rules_dx++dub+dub_deps", "@dub_deps//:vibe"],
    ),
    hub(
        Ecosystem::Fpm,
        r#"x = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")
x.lock(name = "fpm_deps", lock = "//f:fpm.lock.json")"#,
        "fpm_deps",
        ["fpm_deps", "rules_dx++fpm+fpm_deps", "@fpm_deps//:stdlib"],
    ),
    hub(
        Ecosystem::Go,
        r#"bazel_dep(name = "gazelle", version = "0.50.0")
x = use_extension("@gazelle//:extensions.bzl", "go_deps")
x.from_file(go_mod = "//go:go.mod")"#,
        "go",
        [
            "com_github_pkg_errors",
            "gazelle++go_deps+com_github_pkg_errors",
            "@@gazelle++go_deps+org_golang_x_text//cases",
        ],
    ),
    hub(
        Ecosystem::Hex,
        r#"x = use_extension("@rules_dx//elixir:extensions.bzl", "hex")
x.lock(name = "deps", lock = "//ex:hex.lock.json")"#,
        "deps",
        ["deps", "rules_dx++hex+deps", "@deps//:jason"],
    ),
    hub(
        Ecosystem::Julia,
        r#"bazel_dep(name = "rules_julia", version = "0.1.0")
x = use_extension("@rules_julia//julia/pkg:extensions.bzl", "pkg")
x.from_manifest(name = "jl_deps", lockfile = "//jl:Manifest.bazel.json")"#,
        "jl_deps",
        ["jl_deps", "rules_julia++pkg+jl_deps", "@jl_deps//:Glob"],
    ),
    hub(
        Ecosystem::LuaRocks,
        r#"x = use_extension("@rules_dx//lua:extensions.bzl", "luarocks")
x.lock(name = "rocks", lock = "//lua:luarocks.lock.json")"#,
        "rocks",
        ["rocks", "rules_dx++luarocks+rocks", "@rocks//:penlight"],
    ),
    hub(
        Ecosystem::Maven,
        r#"bazel_dep(name = "rules_jvm_external", version = "7.0")
x = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
x.from_toml(name = "maven", libs_versions_toml = "//:gradle/libs.versions.toml")
x.install(name = "maven", lock_file = "//:maven_install.json")"#,
        "maven",
        ["maven", "rules_jvm_external++maven+maven", "@maven//:guava"],
    ),
    hub(
        Ecosystem::Npm,
        r#"bazel_dep(name = "aspect_rules_js", version = "3.6.1")
x = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
x.npm_translate_lock(name = "npm", pnpm_lock = "//:pnpm-lock.yaml")"#,
        "npm",
        [
            "npm",
            "aspect_rules_js++npm+npm",
            "@@aspect_rules_js++npm+npm__react__19.0.0//:pkg",
        ],
    ),
    hub(
        Ecosystem::Nuget,
        r#"x = use_extension("@rules_dx//csharp:extensions.bzl", "nuget")
x.lock(name = "nuget", lock = "//cs:nuget.lock.json")"#,
        "nuget",
        [
            "nuget",
            "rules_dx++nuget+nuget",
            "@@rules_dx++nuget+nuget.test//xunit",
        ],
    ),
    hub(
        Ecosystem::Opam,
        r#"x = use_extension("@rules_dx//ocaml:extensions.bzl", "opam")
x.lock(name = "opam", lock = "//ml:opam.lock.json")"#,
        "opam",
        ["opam", "rules_dx++opam+opam", "@opam//:lwt"],
    ),
    hub(
        Ecosystem::PowerShell,
        r#"x = use_extension("@rules_dx//powershell:extensions.bzl", "powershell")
x.lock(name = "gallery", lock = "//ps:powershell.lock.json")"#,
        "gallery",
        [
            "gallery",
            "rules_dx++powershell+gallery",
            "@gallery//:Pester",
        ],
    ),
    hub(
        Ecosystem::Pub,
        r#"bazel_dep(name = "rules_dart", version = "1.0.0")
x = use_extension("@rules_dart//dart/pub:extensions.bzl", "pub")
x.from_lock(name = "dart_deps", lock = "//dart:pubspec.lock")"#,
        "dart_deps",
        [
            "dart_deps",
            "rules_dart++pub+dart_deps",
            "@dart_deps//:http",
        ],
    ),
    hub(
        Ecosystem::Ruby,
        r#"x = use_extension("@rules_dx//ruby:extensions.bzl", "ruby")
x.lock(name = "gems", lock = "//rb:ruby.lock.json")"#,
        "gems",
        ["gems", "rules_dx++ruby+gems", "@gems//:rack"],
    ),
    hub(
        Ecosystem::SwiftPm,
        r#"x = use_extension("@rules_dx//swift:extensions.bzl", "swiftpm")
x.lock(name = "swiftpkg", lock = "//sw:swiftpm.lock.json")"#,
        "swiftpkg",
        [
            "swiftpkg",
            "rules_dx++swiftpm+swiftpkg",
            "@swiftpkg//swift-argument-parser:ArgumentParser",
        ],
    ),
    hub(
        Ecosystem::Uv,
        r#"bazel_dep(name = "rules_py", version = "2.0.0")
x = use_extension("@rules_py//uv:extensions.bzl", "uv")
x.project(hub_name = "pypi", lock = "//:uv.lock", pyproject = "//:pyproject.toml")"#,
        "pypi",
        ["pypi", "rules_py++uv+pypi", "@pypi//requests"],
    ),
    hub(
        Ecosystem::Zig,
        r#"x = use_extension("@rules_dx//zig:extensions.bzl", "zig")
x.lock(name = "zig_pkgs", lock = "//zig:zig.lock.json")"#,
        "zig_pkgs",
        ["zig_pkgs", "rules_dx++zig+zig_pkgs", "@zig_pkgs//:clap"],
    ),
];

#[test]
fn every_ecosystem_with_a_hub_maps_its_labels_to_its_set() {
    for hub in HUBS {
        let module = format!("{}\nuse_repo(x, \"{}\")\n", hub.module, hub.repo);
        let found = seen(&module, &[hub.input], &[(hub.repo, hub.canonical)]);
        let expected = Seen {
            used: uses(&[hub.set]),
            ..Seen::default()
        };
        assert_eq!(found, expected, "{:?}", hub.ecosystem);
        let unused = seen(&module, &["//app:a.txt"], &[(hub.repo, hub.canonical)]);
        assert_eq!(unused, Seen::default(), "{:?}", hub.ecosystem);
    }
    let without_case: Vec<Ecosystem> = Ecosystem::ALL
        .into_iter()
        .filter(|ecosystem| HUBS.iter().all(|hub| hub.ecosystem != *ecosystem))
        .collect();
    assert_eq!(without_case, [Ecosystem::Bazel]);
}

const GO: &str = r#"bazel_dep(name = "gazelle", version = "0.54.0")
x = use_extension("@gazelle//:extensions.bzl", "go_deps")
x.from_file(go_mod = "//go:go.mod")
use_repo(x, "com_github_pkg_errors")
"#;

const NPM_HUB: &str = r#"bazel_dep(name = "aspect_rules_js", version = "3.6.1")
x = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
x.npm_translate_lock(name = "npm", pnpm_lock = "//:pnpm-lock.yaml")
use_repo(x, "npm")
"#;

fn go_pin(path: &str, version: &str) -> String {
    format!("x.module(path = \"{path}\", sum = \"h1:x=\", version = \"{version}\")\n")
}

#[test]
fn a_package_pinned_beside_a_lock_file_is_named_and_not_credited() {
    let actionlint = go_pin("github.com/rhysd/actionlint", "v1.7.12");
    let override_name =
        "x.module_override(path = \"github.com/pkg/errors\", repo_name = \"errors\")\n";
    let left_pad =
        "x.npm_import(name = \"npm__left-pad\", package = \"left-pad\", version = \"1.3.0\")\n";
    let cases = [
        (GO, actionlint.clone(), "com_github_rhysd_actionlint", false),
        (GO, actionlint, "com_github_pkg_errors", true),
        (GO, String::new(), "com_github_azure_go_autorest", true),
        (GO, String::new(), "com_github_not_in_go_mod", false),
        (
            GO,
            go_pin("github.com/pkg/errors", "v0.10.0"),
            "com_github_pkg_errors",
            false,
        ),
        (
            GO,
            go_pin("github.com/pkg/errors", "0.9.1"),
            "com_github_pkg_errors",
            true,
        ),
        (
            GO,
            go_pin("golang.org/x/text", "v0.30.0"),
            "org_golang_x_text",
            true,
        ),
        (GO, override_name.to_owned(), "errors", true),
        (NPM_HUB, left_pad.to_owned(), "npm__left-pad", false),
        (NPM_HUB, left_pad.to_owned(), "npm__left-pad__links", false),
        (NPM_HUB, left_pad.to_owned(), "npm__react__19.0.0", true),
    ];
    for (module, pin, repository, is_locked) in cases {
        let (alias, canonical, set) = if module == GO {
            (
                "com_github_pkg_errors",
                "gazelle++go_deps+com_github_pkg_errors",
                "go",
            )
        } else {
            (NPM.0, NPM.1, "npm")
        };
        let prefix = canonical.strip_suffix(alias).expect("extension");
        let found = seen(
            &format!("{module}{pin}"),
            &[&format!("@@{prefix}{repository}//:x")],
            &[(alias, canonical)],
        );
        let expected = if is_locked {
            Seen {
                used: uses(&[set]),
                ..Seen::default()
            }
        } else {
            Seen {
                unlocked: vec![format!("@@{prefix}{repository}")],
                ..Seen::default()
            }
        };
        assert_eq!(found, expected, "{repository} {pin}");
    }
}

#[test]
fn what_a_pinned_package_uses_is_found_too() {
    let repo = repo(&format!(
        "{GO}{}",
        go_pin("github.com/rhysd/actionlint", "v1.7.12")
    ));
    let lint = "@@gazelle++go_deps+com_github_rhysd_actionlint//:actionlint";
    let config = "@@gazelle++go_deps+bazel_gazelle_go_repository_config//:all";
    let graph = answer(
        0,
        &graph_stdout(&[
            graph_rule("//app:server", &[lint, config], &[]),
            graph_rule(
                lint,
                &["@@gazelle++go_deps+com_github_pkg_errors//:errors"],
                &[],
            ),
            graph_rule(config, &[], &[]),
        ]),
        "",
    );
    let found = lock_files(
        repo.workspace.path(),
        &Bazel {
            graph,
            ..bazel(
                &[],
                &[(
                    "com_github_pkg_errors",
                    "gazelle++go_deps+com_github_pkg_errors",
                )],
            )
        },
        &[],
        &repo.registry,
        &app_server(),
    )
    .expect("lock files");
    let used: Vec<(&str, &str)> = found
        .used
        .iter()
        .map(|used| (used.set.name.as_str(), used.target.as_str()))
        .collect();
    assert_eq!(used, [("go", lint)]);
    assert_eq!(
        found.unlocked,
        [UsedRepository {
            repository: "@@gazelle++go_deps+com_github_rhysd_actionlint".to_owned(),
            target: "//app:server".to_owned(),
        }]
    );
}

fn unlocked_behind(module: &str, input: &str, behind: &str, mapping: &[(&str, &str)]) -> Seen {
    let repo = repo(module);
    let graph = answer(
        0,
        &graph_stdout(&[
            graph_rule("//app:server", &[input], &[]),
            graph_rule(input, &[behind], &[]),
            graph_rule(behind, &[], &[]),
        ]),
        "",
    );
    let found = lock_files(
        repo.workspace.path(),
        &Bazel {
            graph,
            ..bazel(&[], mapping)
        },
        &[],
        &repo.registry,
        &app_server(),
    )
    .expect("lock files");
    Seen {
        unlocked: found
            .unlocked
            .into_iter()
            .map(|unlocked| format!("{} through {}", unlocked.repository, unlocked.target))
            .collect(),
        unmapped: Vec::new(),
        used: found
            .used
            .into_iter()
            .map(|used| (used.set.name.clone(), used.target))
            .collect(),
    }
}

#[test]
fn a_version_raised_behind_a_required_go_module_is_named() {
    let module = format!("{GO}{}", go_pin("golang.org/x/net", "v0.66.0"));
    let grpc = "@@gazelle++go_deps+org_golang_google_grpc//:grpc";
    let found = unlocked_behind(
        &module,
        grpc,
        "@@gazelle++go_deps+org_golang_x_net//trace",
        &[(
            "com_github_pkg_errors",
            "gazelle++go_deps+com_github_pkg_errors",
        )],
    );
    assert_eq!(
        found,
        Seen {
            unlocked: vec![format!(
                "@@gazelle++go_deps+org_golang_x_net through {grpc}"
            )],
            used: vec![("go".to_owned(), "//app:server".to_owned())],
            ..Seen::default()
        }
    );
}

#[test]
fn a_pinned_package_behind_a_locked_one_is_named_in_every_ecosystem() {
    let import = "x.npm_import(name = \"chalk_501\", package = \"chalk\", version = \"5.0.1\")\n";
    let chalk = "@@aspect_rules_js++npm+chalk_501";
    let actionlint = "@@gazelle++go_deps+com_github_rhysd_actionlint";
    for hub in HUBS {
        let is_npm = hub.ecosystem == Ecosystem::Npm;
        let module = format!(
            "{}\n{}use_repo(x, \"{}\")\n",
            hub.module,
            if is_npm { import } else { "" },
            hub.repo
        );
        let prefix = hub.canonical.strip_suffix(hub.repo).expect("extension");
        let own = format!("@@{prefix}part_of_the_hub");
        for (behind, is_named) in [
            (actionlint, true),
            (chalk, true),
            (own.as_str(), hub.ecosystem == Ecosystem::Go),
        ] {
            let found = unlocked_behind(
                &module,
                hub.input,
                &format!("{behind}//:pkg"),
                &[(hub.repo, hub.canonical)],
            );
            let unlocked = if is_named {
                vec![format!("{behind} through {}", hub.input)]
            } else {
                Vec::new()
            };
            assert_eq!(
                found,
                Seen {
                    unlocked,
                    used: vec![(hub.set.to_owned(), "//app:server".to_owned())],
                    ..Seen::default()
                },
                "{:?} {behind}",
                hub.ecosystem
            );
        }
    }
}

#[test]
fn only_a_locked_go_module_that_is_not_downloaded_is_a_gap() {
    for hub in HUBS {
        let repo = repo(&format!("{}\nuse_repo(x, \"{}\")\n", hub.module, hub.repo));
        let ready = bazel(&[hub.input], &[(hub.repo, hub.canonical)]);
        let graph = QueryResult {
            code: Some(3),
            stderr: format!(
                "ERROR: /w/app/BUILD:1:1: no such package '{}': download is disabled and referenced by '//app:lib'\n",
                hub.input.split(':').next().expect("package")
            )
            .into_bytes(),
            ..ready.graph.clone()
        };
        let found = lock_files(
            repo.workspace.path(),
            &Bazel { graph, ..ready },
            &[],
            &repo.registry,
            &app_server(),
        )
        .expect("lock files");
        assert_eq!(found.used.len(), 1, "{:?}", hub.ecosystem);
        assert_eq!(
            !found.unread.is_empty(),
            hub.ecosystem == Ecosystem::Go,
            "{:?}",
            hub.ecosystem
        );
    }
}

#[test]
fn a_go_mod_that_cannot_be_read_is_an_error_only_for_a_scope_that_uses_go() {
    let go = "@com_github_pkg_errors//:errors";
    let mapping = [(
        "com_github_pkg_errors",
        "gazelle++go_deps+com_github_pkg_errors",
    )];
    for text in [None, Some("module example.com/m\nrequire nonsense\n")] {
        let repo = repo(GO);
        let manifest = repo.workspace.path().join("go/go.mod");
        match text {
            Some(broken) => fs::write(&manifest, broken).expect("go.mod"),
            None => fs::remove_file(&manifest).expect("go.mod"),
        }
        let run = |input: &str| {
            lock_files(
                repo.workspace.path(),
                &bazel(&[input], &mapping),
                &[],
                &repo.registry,
                &app_server(),
            )
            .map(|found| found.used.len())
        };
        let Err(LockFilesError::Sets(error)) = run(go) else {
            panic!("{text:?} is no error");
        };
        assert_eq!(
            error.location().map(|location| location.file().to_owned()),
            Some("go/go.mod".to_owned())
        );
        assert_eq!(run("//app:a.txt"), Ok(0), "{text:?}");
    }
}

const TWO_NPM: &str = r#"bazel_dep(name = "aspect_rules_js", version = "3.6.1")
npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
npm.npm_translate_lock(name = "npm", pnpm_lock = "//:pnpm-lock.yaml")
npm.npm_translate_lock(name = "npm__dev", pnpm_lock = "//dev:pnpm-lock.yaml")
"#;

const NPM: (&str, &str) = ("npm", "aspect_rules_js++npm+npm");

#[test]
fn a_repository_belongs_to_the_hub_its_real_name_starts_with() {
    type Case<'case> = (&'case str, &'case str, Vec<(&'case str, &'case str)>, Seen);

    let same = "use_repo(npm, \"npm\", \"npm__dev\")\n";
    let renamed = "use_repo(npm, web = \"npm\")\n";
    let spread = "use_repo(npm, **{\"web.js\": \"npm\"})\n";
    let dev = ("npm__dev", "aspect_rules_js++npm+npm__dev");
    let used = |names: &[&str]| Seen {
        used: uses(names),
        ..Seen::default()
    };
    let cases: [Case<'_>; 7] = [
        (
            same,
            "@@aspect_rules_js++npm+npm__dev__vite__1//:pkg",
            vec![NPM, dev],
            used(&["npm__dev"]),
        ),
        (
            same,
            "@@aspect_rules_js++npm+npm__react__19//:pkg",
            vec![NPM, dev],
            used(&["npm"]),
        ),
        (
            renamed,
            "@web//:react",
            vec![("web", NPM.1)],
            used(&["npm"]),
        ),
        (
            spread,
            "@web.js//:react",
            vec![("web.js", NPM.1)],
            used(&["npm"]),
        ),
        (
            renamed,
            "@web//:react",
            vec![("web", "+npm2+npm")],
            used(&["npm"]),
        ),
        (
            renamed,
            "@@aspect_rules_js++npm+npmrc//:x",
            vec![("web", NPM.1)],
            Seen {
                unlocked: strings(&["@@aspect_rules_js++npm+npmrc"]),
                ..Seen::default()
            },
        ),
        (
            renamed,
            "@web//:react",
            vec![("web", "vendored+")],
            Seen {
                unmapped: strings(&["npm__dev"]),
                used: uses(&["npm"]),
                ..Seen::default()
            },
        ),
    ];
    for (imports, input, mapping, expected) in cases {
        let found = seen(&format!("{TWO_NPM}{imports}"), &[input], &mapping);
        assert_eq!(found, expected, "{imports} {input}");
    }
}

#[test]
fn a_gap_is_named_instead_of_dropped() {
    let no_import = seen(TWO_NPM, &["@@aspect_rules_js++npm+npm//:react"], &[]);
    assert_eq!(
        no_import,
        Seen {
            unlocked: strings(&["@@aspect_rules_js++npm+npm"]),
            unmapped: strings(&["npm", "npm__dev"]),
            ..Seen::default()
        }
    );
    let no_lock = seen(
        r#"bazel_dep(name = "rules_jvm_external", version = "7.0")
maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.from_toml(name = "maven", libs_versions_toml = "//:gradle/libs.versions.toml")
maven.install(name = "maven", lock_file = "//:maven_install.json")
maven.install(name = "loose")
use_repo(maven, "loose", "maven")
"#,
        &["@loose//:guava", "@bazel_skylib//lib:paths.bzl"],
        &[
            ("bazel_skylib", "bazel_skylib+"),
            ("loose", "rules_jvm_external++maven+loose"),
            ("maven", "rules_jvm_external++maven+maven"),
        ],
    );
    assert_eq!(
        no_lock,
        Seen {
            unlocked: strings(&["@loose"]),
            ..Seen::default()
        }
    );
}

#[test]
fn a_lock_file_behind_another_module_is_found() {
    let repo = repo(
        r#"bazel_dep(name = "rules_jvm_external", version = "7.0")
maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.from_toml(name = "maven", libs_versions_toml = "//:gradle/libs.versions.toml")
maven.install(name = "maven", lock_file = "//:maven_install.json")
use_repo(maven, "maven")
"#,
    );
    let tool = "@@rules_android+//tools:desugar";
    let graph = answer(
        3,
        &graph_stdout(&[
            graph_rule("//app:server", &["@rules_android//tools:config"], &[]),
            graph_rule("@rules_android//tools:config", &[tool], &[]),
            graph_rule(
                tool,
                &[
                    "@@rules_jvm_external++maven+maven//:guava",
                    "@@rules_android++sdk+mac//:sdk",
                ],
                &[],
            ),
        ]),
        &format!(
            "ERROR: /o/external/rules_android+/tools/BUILD:1:1: no such package '@@rules_android++sdk+mac//': download is disabled and referenced by '{tool}'\n"
        ),
    );
    let mapping = [
        ("maven", "rules_jvm_external++maven+maven"),
        ("rules_android", "rules_android+"),
    ];
    let found = lock_files(
        repo.workspace.path(),
        &Bazel {
            graph,
            ..bazel(&[], &mapping)
        },
        &[],
        &repo.registry,
        &app_server(),
    )
    .expect("lock files");
    let used: Vec<(&str, &str)> = found
        .used
        .iter()
        .map(|used| (used.set.name.as_str(), used.target.as_str()))
        .collect();
    assert_eq!(used, [("maven", tool)]);
    assert_eq!(
        found.unread,
        [UsedRepository {
            repository: "@@rules_android++sdk+mac".to_owned(),
            target: tool.to_owned(),
        }]
    );
}

#[test]
fn a_lock_extension_that_only_another_module_imports_is_named() {
    for (repository, is_named) in HUBS.iter().map(|hub| (hub.canonical, true)).chain([
        ("rules_jvm_external+7.0+maven+maven", true),
        ("rules_jvm_external++maven2+maven", true),
        ("rules_flutter++pub+app_deps", true),
        ("rules_dx++quality_maven+maven", true),
        ("rules_dx++terraform+providers", true),
        ("rules_dx++tools+shfmt", false),
        ("rules_jvm_external+", false),
        ("rules_android++sdk+maven", false),
        ("+maven+maven", false),
    ]) {
        let found = seen(
            "bazel_dep(name = \"rules_android\", version = \"0.7.2\")\n",
            &[&format!("@@{repository}//:guava")],
            &[("rules_android", "rules_android+")],
        );
        let unlocked = if is_named {
            vec![format!("@@{repository}")]
        } else {
            Vec::new()
        };
        assert_eq!(
            found,
            Seen {
                unlocked,
                ..Seen::default()
            },
            "{repository}"
        );
    }
}

#[test]
fn two_projects_of_one_hub_are_both_used() {
    let module = r#"bazel_dep(name = "rules_py", version = "2.0.0")
uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "pypi", lock = "//a:uv.lock", pyproject = "//a:pyproject.toml")
uv.project(hub_name = "pypi", lock = "//b:uv.lock", pyproject = "//b:pyproject.toml")
use_repo(uv, "pypi")
"#;
    let found = seen(
        module,
        &["@pypi//requests"],
        &[("pypi", "rules_py++uv+pypi")],
    );
    assert_eq!(found.used, uses(&["pypi-a", "pypi-b"]));
}

#[test]
fn an_answer_that_cannot_be_read_is_an_error() {
    let repo = repo(&format!("{TWO_NPM}use_repo(npm, \"npm\")\n"));
    let good = || bazel(&["@npm//:react"], &[NPM]);
    let run = |bazel: &Bazel| {
        lock_files(
            repo.workspace.path(),
            bazel,
            &[],
            &repo.registry,
            &app_server(),
        )
        .map(|found| found.used.len())
    };
    assert_eq!(run(&good()), Ok(1));
    let broken_mappings = [
        answer(1, "", "ERROR: no module\n"),
        answer(0, "not json", ""),
        answer(0, "{\"other\": \"other+\"}", ""),
    ];
    for mapping in broken_mappings {
        let text = String::from_utf8_lossy(&mapping.stdout).into_owned();
        let result = run(&Bazel { mapping, ..good() });
        assert!(
            matches!(result, Err(LockFilesError::Mapping(_))),
            "{text}: {result:?}"
        );
    }
    let graph = answer(7, "", "ERROR: boom\n");
    let result = run(&Bazel { graph, ..good() });
    assert!(
        matches!(
            result,
            Err(LockFilesError::Graph(UsedRepositoriesError::Query(_)))
        ),
        "{result:?}"
    );
    let bazel = good();
    let _count = run(&bazel);
    let calls = bazel.argv.borrow();
    let query = calls.last().expect("a query");
    assert!(
        query.contains(&"--repository_disable_download".to_owned()),
        "{query:?}"
    );
}

#[test]
fn a_repository_of_an_isolated_go_use_follows_only_the_pins_of_that_use() {
    let app = "rules_dx++_go_deps+++go_app+com_github_pkg_errors";
    for (pinned, expected) in [
        (
            "go_svc",
            Seen {
                used: uses(&["go_app"]),
                ..Seen::default()
            },
        ),
        (
            "go_app",
            Seen {
                unlocked: vec![format!("@@{app}")],
                ..Seen::default()
            },
        ),
    ] {
        let module = format!(
            r#"bazel_dep(name = "rules_dx", version = "1.0.0")
go_app = use_extension("@rules_dx//go:extensions.bzl", "go_deps", isolate = True)
go_app.from_file(go_mod = "//go:go.mod")
use_repo(go_app, com_github_pkg_errors_app = "com_github_pkg_errors")
go_svc = use_extension("@rules_dx//go:extensions.bzl", "go_deps", isolate = True)
{pinned}.module(path = "github.com/pkg/errors", sum = "h1:x=", version = "v0.10.0")
"#
        );
        let found = seen(
            &module,
            &[&format!("@@{app}//:errors")],
            &[("com_github_pkg_errors_app", app)],
        );
        assert_eq!(found, expected, "{pinned}");
    }
}
