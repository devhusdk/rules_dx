use super::{NPM_EXT, UV_EXT};
use crate::dependency_sets::{MODULE_BAZEL, load, locked_members};
use dx_error::Location;
use std::fs;

struct Case {
    files: &'static [(&'static str, &'static str)],
    members: &'static [&'static str],
    module: String,
}

fn tag(language: &str, extension: &str, call: &str) -> String {
    format!(
        "{extension} = use_extension(\"@rules_dx//{language}:extensions.bzl\", \"{extension}\")\n{extension}.{call}\n"
    )
}

#[test]
fn a_lock_covers_the_members_its_workspace_lists() {
    let cabal = tag(
        "haskell",
        "cabal",
        "lock(name = \"set\", lock = \"//hs:cabal.lock.json\")",
    );
    let hex = tag(
        "elixir",
        "hex",
        "lock(name = \"set\", lock = \"//ex:hex.lock.json\")",
    );
    let cases = [
        Case {
            files: &[(
                "web/pnpm-lock.yaml",
                "lockfileVersion: '9.0'\n\nimporters:\n\n  .:\n    dependencies:\n      a:\n        specifier: 1.0.0\n        version: 1.0.0\n\n  '@x/ui': {}\n\n  ../shared:\n    dependencies: {}\n\npackages:\n\n  a@1.0.0:\n    resolution: {}\n",
            )],
            members: &[
                "web/package.json",
                "web/@x/ui/package.json",
                "shared/package.json",
            ],
            module: format!(
                "{NPM_EXT}npm.npm_translate_lock(name = \"set\", pnpm_lock = \"//web:pnpm-lock.yaml\")\n"
            ),
        },
        Case {
            files: &[(
                "py/uv.lock",
                "version = 1\n[[package]]\nname = \"root\"\nsource = { virtual = \".\" }\n[[package]]\nname = \"lib\"\nsource = { editable = \"libs/lib\" }\n[[package]]\nname = \"idna\"\nversion = \"3\"\nsource = { registry = \"https://pypi.org/simple\" }\n",
            )],
            members: &["py/pyproject.toml", "py/libs/lib/pyproject.toml"],
            module: format!(
                "{UV_EXT}uv.project(hub_name = \"set\", lock = \"//py:uv.lock\", pyproject = \"//py:pyproject.toml\")\n"
            ),
        },
        Case {
            files: &[
                (
                    "app/pubspec.yaml",
                    "name: app\nworkspace:\n  - tool\n  - packages/*\n",
                ),
                ("app/packages/a/pubspec.yaml", ""),
                ("app/tool/pubspec.yaml", ""),
                ("app/other/pubspec.yaml", ""),
            ],
            members: &["app/tool/pubspec.yaml", "app/packages/a/pubspec.yaml"],
            module: tag(
                "dart",
                "pub",
                "from_lock(name = \"set\", lock = \"//app:pubspec.lock\")",
            ),
        },
        Case {
            files: &[("jl/Project.toml", "[workspace]\nprojects = [\"test\"]\n")],
            members: &["jl/test/Project.toml"],
            module: tag(
                "julia",
                "julia",
                "from_manifest(name = \"set\", lockfile = \"//jl:Manifest.bazel.json\")",
            ),
        },
        Case {
            files: &[
                (
                    "hs/cabal.project",
                    "packages: .\n  ./lib/\n  pkgs/*/*.cabal\n",
                ),
                ("hs/app.cabal", ""),
                ("hs/lib/lib.cabal", ""),
                ("hs/pkgs/a/a.cabal", ""),
                ("hs/other/other.cabal", ""),
            ],
            members: &["hs/app.cabal", "hs/lib/lib.cabal", "hs/pkgs/a/a.cabal"],
            module: cabal.clone(),
        },
        Case {
            files: &[
                ("hs/cabal.project", "index-state: 2026-10-01T00:00:00Z\n"),
                ("hs/app.cabal", ""),
                ("hs/lib/lib.cabal", ""),
            ],
            members: &["hs/app.cabal"],
            module: cabal,
        },
        Case {
            files: &[("lua/app.rockspec", ""), ("lua/sub/other.rockspec", "")],
            members: &["lua/app.rockspec"],
            module: tag(
                "lua",
                "luarocks",
                "lock(name = \"set\", lock = \"//lua:luarocks.lock.json\")",
            ),
        },
        Case {
            files: &[
                (
                    "ex/mix.exs",
                    "def project do\n  [\n    apps_path: \"apps\",\n    # apps: [:api],\n    extra_applications: [:logger]\n  ]\nend\n",
                ),
                ("ex/apps/api/mix.exs", ""),
                ("ex/apps/web/mix.exs", ""),
                ("ex/other/mix.exs", ""),
            ],
            members: &["ex/apps/api/mix.exs", "ex/apps/web/mix.exs"],
            module: hex.clone(),
        },
        Case {
            files: &[
                (
                    "ex/mix.exs",
                    "def project, do: [apps_path: \"apps\", other_apps: [:api], apps: [\n    :web,\n  ], version: \"0.1.0\"]\n",
                ),
                ("ex/apps/api/mix.exs", ""),
                ("ex/apps/web/mix.exs", ""),
                ("ex/other/mix.exs", ""),
            ],
            members: &["ex/apps/web/mix.exs"],
            module: hex.clone(),
        },
        Case {
            files: &[
                (
                    "ex/mix.exs",
                    "def project, do: [apps_path: \"apps\", apps: only()]\n",
                ),
                ("ex/apps/api/mix.exs", ""),
                ("ex/apps/web/mix.exs", ""),
                ("ex/other/mix.exs", ""),
            ],
            members: &[],
            module: hex.clone(),
        },
        Case {
            files: &[
                (
                    "ex/mix.exs",
                    "# apps_path: \"apps\"\ndef project, do: [app: :one]\n",
                ),
                ("ex/apps/api/mix.exs", ""),
                ("ex/apps/web/mix.exs", ""),
                ("ex/other/mix.exs", ""),
            ],
            members: &[],
            module: hex,
        },
        Case {
            files: &[("infra/main.bicep", ""), ("infra/sub/other.bicep", "")],
            members: &["infra/main.bicep"],
            module: tag(
                "bicep",
                "bicep",
                "lock(name = \"set\", lock = \"//infra:bicep.lock.json\")",
            ),
        },
    ];
    for case in cases {
        let scratch = dx_test_scratch::tempdir("dx-dependency-sets-members-");
        let root = scratch.path();
        drop(dx_testing::write_at(root, MODULE_BAZEL, &case.module));
        for (rel, text) in case.files {
            drop(dx_testing::write_at(root, rel, text));
        }
        let registry = load(root).expect("loads").expect("hubs");
        let mut found: Vec<String> = registry
            .sets
            .iter()
            .flat_map(|set| locked_members(root, set).expect("members"))
            .collect();
        let mut wanted = dx_testing::cli::strings(case.members);
        found.sort_unstable();
        wanted.sort_unstable();
        assert_eq!(found, wanted, "{}", case.module);
    }
}

#[test]
fn a_file_that_lists_members_covers_nothing_only_when_it_is_absent() {
    for (module, rel, broken) in [
        (
            format!(
                "{UV_EXT}uv.project(hub_name = \"set\", lock = \"//app:uv.lock\", pyproject = \"//app:pyproject.toml\")\n"
            ),
            "app/uv.lock",
            Some("version = 1\n[[package]]\nname = \"root\"\n"),
        ),
        (
            format!(
                "{NPM_EXT}npm.npm_translate_lock(name = \"set\", pnpm_lock = \"//app:pnpm-lock.yaml\")\n"
            ),
            "app/pnpm-lock.yaml",
            Some("lockfileVersion: '9.0'\n<<: [\n"),
        ),
        (
            tag(
                "julia",
                "julia",
                "from_manifest(name = \"set\", lockfile = \"//app:Manifest.bazel.json\")",
            ),
            "app/Project.toml",
            Some("name = \"a\"\n[workspace\n"),
        ),
        (
            tag(
                "dart",
                "pub",
                "from_lock(name = \"set\", lock = \"//app:pubspec.lock\")",
            ),
            "app/pubspec.yaml",
            None,
        ),
        (
            tag(
                "haskell",
                "cabal",
                "lock(name = \"set\", lock = \"//app:cabal.lock.json\")",
            ),
            "app/cabal.project",
            None,
        ),
        (
            tag(
                "elixir",
                "hex",
                "lock(name = \"set\", lock = \"//app:hex.lock.json\")",
            ),
            "app/mix.exs",
            None,
        ),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-dependency-sets-members-");
        let root = scratch.path();
        drop(dx_testing::write_at(root, MODULE_BAZEL, module));
        let registry = load(root).expect("loads").expect("hubs");
        let members = || locked_members(root, &registry.sets[0]);
        assert_eq!(members(), Ok(Vec::new()), "{rel}");
        if let Some(text) = broken {
            drop(dx_testing::write_at(root, rel, text));
            let error = members().expect_err(rel);
            assert_eq!(
                error
                    .location()
                    .map(|at| (at.file().to_owned(), at.line().is_some())),
                Some((rel.to_owned(), true))
            );
            fs::remove_file(root.join(rel)).expect("removed");
        }
        fs::create_dir_all(root.join(rel)).expect("directory");
        let error = members().expect_err(rel);
        assert_eq!(error.location(), Some(Location::new(rel)));
    }
}
