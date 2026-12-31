#[cfg(test)]
mod tests {
    use dx_nested_core as nested;
    use std::collections::BTreeSet;

    type Files<'text> = &'text [(&'text str, &'text str)];

    const MODULE: &str = r#"module(name = "rules_dx")

dx_langs = use_extension("//core/modules:extensions.bzl", "dx_langs")
use_repo(dx_langs, "dx_langs")

dx = use_extension("//core:extensions.bzl", "dx")
dx.tools(language = "cc", format = ["clang_format"], lint = ["clang_tidy"], typecheck = [])
dx.tools(language = "css", format = [], lint = ["ast_grep", "stylelint"])
dx.tools(language = "elixir", format = [], lint = ["credo"], typecheck = [])
dx.tools(language = "fortran", format = [], lint = ["fortitude"], typecheck = [])
dx.tools(language = "javascript", format = [], lint = ["eslint"])
dx.tools(language = "json", format = [], lint = ["biome"])
dx.tools(language = "kotlin", format = [], lint = ["detekt"], typecheck = [])
dx.tools(language = "lua", format = ["stylua"], lint = ["selene"], typecheck = ["luals"])
dx.tools(language = "markdown", format = [], lint = ["vale"])
dx.tools(language = "php", format = [], lint = ["phpcs"], typecheck = ["phpstan"])
dx.tools(language = "python", format = [], lint = ["ruff"], typecheck = ["ty"])
dx.tools(language = "ruby", format = [], lint = ["rubocop"], typecheck = [])
dx.tools(language = "scala", format = [], lint = ["scalafix"], typecheck = [])
dx.tools(language = "terraform", format = [], lint = ["tflint"], typecheck = [])
dx.tools(language = "toml", format = [], lint = ["tombi"], typecheck = [])
dx.tools(language = "yaml", format = [], lint = ["yamllint"], typecheck = [])
use_repo(dx, "dx_workspace")

local_repository = use_repo_rule("@bazel_tools//tools/build_defs/repo:local.bzl", "local_repository")
local_repository(name = "dx_tools_registry", path = "registry")

dx_lang_settings = use_repo_rule("//config:lang_settings.bzl", "dx_lang_settings")
dx_lang_settings(name = "dx_lang_settings")
"#;

    const EXTENSIONS: &str = r#"load("//core/quality:workspace_extension.bzl", _dx = "dx")

dx = _dx
"#;

    const CORE_DEFS: &str = r#"load("//core/quality:native_config.bzl", _dx_tool_config = "dx_tool_config")

dx_tool_config = _dx_tool_config

def dx_generated_policy(name, **_kwargs):
    native.filegroup(name = name)
"#;

    const FAMILIES: &str = "--repo_env=DX_FAMILIES=ansible,api_spec,cc,cloudformation,core,csharp,css,dockerfile,elixir,erlang,fortran,fsharp,gherkin,javascript,json,julia,kotlin,latex,lua,markdown,perl,php,python,qml,ruby,scala,swift,terraform,yaml";

    const OFF_TOOLS_BUILD: &str = r#"load("@dx_workspace//:defs.bzl", "OFF_TOOL_FLAGS")

[filegroup(name = flag) for flag in OFF_TOOL_FLAGS]
"#;

    const BASE: &str = ".cache/dx/config/ruff/base.toml";

    struct Step {
        configs: &'static str,
        edits: &'static [(&'static str, &'static str)],
        name: &'static str,
        nested: &'static [&'static str],
        ruff: Result<&'static [&'static str], &'static str>,
        vale: &'static [&'static str],
    }

    const STEPS: [Step; 10] = [
        Step {
            configs: ".vale.ini,ruff.toml",
            edits: &[
                ("ruff.toml", "extend = \"configs/base.toml\"\n"),
                (".vale.ini", "StylesPath = styles\n"),
                ("styles/Dx/First.yml", "extends: existence\n"),
            ],
            name: "a reference to a missing file",
            nested: &[],
            ruff: Err("configs/base.toml"),
            vale: &[".vale.ini", "styles/Dx/First.yml"],
        },
        Step {
            configs: ".vale.ini,ruff.toml",
            edits: &[("configs/base.toml", "line-length = 100\n")],
            name: "the missing file is written",
            nested: &[],
            ruff: Ok(&["configs/base.toml", "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml"],
        },
        Step {
            configs: ".vale.ini,ruff.toml",
            edits: &[("styles/Dx/Second.yml", "extends: existence\n")],
            name: "a new file under the vale styles",
            nested: &[],
            ruff: Ok(&["configs/base.toml", "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
        Step {
            configs: ".vale.ini,ruff.toml",
            edits: &[("configs/BUILD.bazel", ""), ("styles/Dx/BUILD.bazel", "")],
            name: "a package around the referenced files",
            nested: &[],
            ruff: Ok(&["configs/base.toml", "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
        Step {
            configs: ".vale.ini,ruff.toml",
            edits: &[("ruff.toml", "extend = \"../shared/ruff.toml\"\n")],
            name: "a reference to a file outside the repo",
            nested: &[],
            ruff: Err("../shared/ruff.toml"),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
        Step {
            configs: ".vale.ini,ruff.toml",
            edits: &[(
                "ruff.toml",
                "extend = \".cache/dx/config/ruff/base.toml\"\nline-length = 100\n",
            )],
            name: "a config on the shipped base, which is not in the workspace",
            nested: &[],
            ruff: Ok(&[BASE, "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
        Step {
            configs: ".vale.ini,a/ruff.toml,gone/ruff.toml",
            edits: &[
                ("a/BUILD.bazel", ""),
                ("a/ruff.toml", "extend = \"b.toml\"\n"),
                ("a/b.toml", "extend = \"../ruff.toml\"\n"),
            ],
            name: "a config in a folder on the root file that dx makes",
            nested: &["a/b.toml", "a/ruff.toml"],
            ruff: Ok(&[BASE, "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
        Step {
            configs: ".vale.ini,a/ruff.toml",
            edits: &[("a/ruff.toml", "extend = \"no.toml\"\n")],
            name: "a config in a folder that names a missing file",
            nested: &["a/ruff.toml", "ruff_unbound_0"],
            ruff: Ok(&[BASE, "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
        Step {
            configs: ".vale.ini,@types/ruff.toml,ruff.toml",
            edits: &[
                ("@cfg/base.toml", "line-length = 100\n"),
                ("@types/ruff.toml", "line-length = 80\n"),
                ("ruff.toml", "extend = \"@cfg/base.toml\"\n"),
            ],
            name: "folders whose names start with an at sign",
            nested: &["@types/ruff.toml"],
            ruff: Ok(&["@cfg/base.toml", "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
        Step {
            configs: ".vale.ini,docs/.vale.ini,ruff.toml",
            edits: &[
                (
                    ".vale.ini",
                    "StylesPath = .cache/dx/config/vale/styles\n[*]\nDx.Filler = NO\n",
                ),
                ("docs/.vale.ini", "StylesPath = no\n"),
            ],
            name: "a config on the shipped vale styles, and one in a folder that vale does not read",
            nested: &[],
            ruff: Ok(&["@cfg/base.toml", "ruff.toml"]),
            vale: &[
                ".cache/dx/config/vale/styles/.vale-config/base.ini",
                ".cache/dx/config/vale/styles/Dx/Filler.yml",
                ".cache/dx/config/vale/styles/Dx/Markers.yml",
                ".cache/dx/config/vale/styles/Dx/Placeholders.yml",
                ".vale.ini",
            ],
        },
    ];

    #[track_caller]
    fn bound(case: &nested::Case, configs: &str, tool: &str, step: &str) -> BTreeSet<String> {
        let target = format!("@dx_workspace//:{tool}");
        let files = case.bazel(&["cquery", FAMILIES, configs, "--output=files", &target]);
        assert!(
            files.status.success(),
            "{step}: {target}:\n{}",
            files.combined()
        );
        files
            .stdout
            .lines()
            .filter_map(|line| line.split_once("+dx_workspace/"))
            .map(|(_, path)| path.to_owned())
            .collect()
    }

    #[track_caller]
    fn nested_files(
        case: &nested::Case,
        configs: &str,
        tool: &str,
        step: &str,
    ) -> BTreeSet<String> {
        let labels = case.bazel(&[
            "query",
            FAMILIES,
            configs,
            &format!("labels(nested, @dx_workspace//:{tool})"),
        ]);
        assert!(labels.status.success(), "{step}:\n{}", labels.combined());
        labels
            .stdout
            .lines()
            .filter_map(|line| line.split_once("dx_workspace//:"))
            .map(|(_, path)| path.to_owned())
            .collect()
    }

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    #[test]
    fn root_configs_follow_the_workspace_and_a_bad_reference_fails_only_its_own_tool() {
        let case = nested::case("workspace_repo");
        case.write("BUILD.bazel", "");
        case.write("MODULE.bazel", MODULE);
        case.write_sources("DX_WORKSPACE_REPO_SOURCES");
        case.write("registry/BUILD.bazel", "");
        case.write("registry/REPO.bazel", "");
        case.write(
            "registry/tools_registry.bzl",
            &dx_testing::read(&dx_testing::env_rlocation("DX_TOOLS_REGISTRY")),
        );
        case.write("core/defs.bzl", CORE_DEFS);
        case.write("platforms/BUILD.bazel", "");
        case.write("core/extensions.bzl", EXTENSIONS);

        for step in STEPS {
            for (path, text) in step.edits {
                case.write(path, text);
            }
            let name = step.name;
            let configs = format!("--repo_env=DX_CONFIGS={}", step.configs);
            let nested = nested_files(&case, &configs, "ruff", name);
            assert_eq!(nested, set(step.nested), "{name}: nested");
            assert_eq!(
                bound(&case, &configs, "vale", name),
                set(step.vale),
                "{name}: vale"
            );
            let vale = case.bazel(&["build", FAMILIES, &configs, "@dx_workspace//:vale"]);
            assert!(vale.status.success(), "{name}:\n{}", vale.combined());
            let files = bound(&case, &configs, "ruff", name);
            let ruff = case.bazel(&["build", FAMILIES, &configs, "@dx_workspace//:ruff"]);
            match step.ruff {
                Ok(paths) => {
                    assert_eq!(files, set(paths), "{name}: ruff");
                    assert!(ruff.status.success(), "{name}:\n{}", ruff.combined());
                }
                Err(reference) => {
                    assert!(!ruff.status.success(), "{name}: ruff builds");
                    assert!(
                        ruff.combined().contains(reference),
                        "{name}: the error does not name `{reference}`:\n{}",
                        ruff.combined()
                    );
                }
            }
        }

        case.write(".rubocop.yml", "inherit_from: .rubocop_todo.yml\n");
        case.write(".rubocop_todo.yml", "inherit_from: [cops/base.yml]\n");
        case.write(
            "cops/base.yml",
            "inherit_from: ../.cache/dx/config/rubocop/base.yml\nrequire:\n  - rubocop-rails\n  - ./acme\n",
        );
        case.write("cops/acme.rb", "");
        let with_rubocop = "--repo_env=DX_CONFIGS=.rubocop.yml";
        let rubocop = || case.bazel(&["build", FAMILIES, with_rubocop, "@dx_workspace//:rubocop"]);
        assert_eq!(
            bound(&case, with_rubocop, "rubocop", "a RuboCop config"),
            set(&[
                ".cache/dx/config/rubocop/base.yml",
                ".rubocop.yml",
                ".rubocop_todo.yml",
                "cops/acme.rb",
                "cops/base.yml",
            ]),
            "files that other files name"
        );
        let whole = rubocop();
        assert!(whole.status.success(), "{}", whole.combined());
        case.write(".rubocop_todo.yml", "inherit_from: cops/*.yml\n");
        let glob = rubocop();
        assert!(!glob.status.success(), "a glob builds");
        for want in [".rubocop_todo.yml", "`cops/*.yml`", "only a plain path"] {
            assert!(
                glob.combined().contains(want),
                "no {want}:\n{}",
                glob.combined()
            );
        }

        case.write(
            "phpstan.neon",
            "includes:\n\t- .cache/dx/config/phpstan/base.neon\n\t- phar://phpstan.phar/conf/bleedingEdge.neon\n\t- vendor/phpstan/phpstan-strict-rules/rules.neon\n\t- stan/more.neon\nparameters:\n\tstubFiles: [stan/a.stub]\n",
        );
        case.write(
            "stan/more.neon",
            "includes: [baseline.php, by-version.neon.php]\nparameters:\n\tbootstrapFiles:\n\t\t- boot.php\n\tscanFiles:\n\t\t- ../scan.php\n",
        );
        case.write(
            "stan/by-version.neon.php",
            "<?php\nreturn [\"includes\" => [__DIR__ . \"/version.neon\", __DIR__ . '/missing-' . PHP_MAJOR_VERSION . '.neon']];\n",
        );
        case.write("stan/version.neon", "parameters:\n\tignoreErrors: []\n");
        for file in [
            "scan.php",
            "stan/a.stub",
            "stan/baseline.php",
            "stan/boot.php",
        ] {
            case.write(file, "<?php\n");
        }
        let with_phpstan = "--repo_env=DX_CONFIGS=phpstan.neon";
        let phpstan = || case.bazel(&["build", FAMILIES, with_phpstan, "@dx_workspace//:phpstan"]);
        assert_eq!(
            bound(&case, with_phpstan, "phpstan", "a PHPStan config"),
            set(&[
                ".cache/dx/config/phpstan/base.neon",
                "phpstan.neon",
                "scan.php",
                "stan/a.stub",
                "stan/baseline.php",
                "stan/boot.php",
                "stan/by-version.neon.php",
                "stan/more.neon",
                "stan/version.neon",
            ]),
            "files that a PHPStan config names"
        );
        let chain = phpstan();
        assert!(chain.status.success(), "{}", chain.combined());
        for (include, reason) in [
            ("%rootDir%/a.neon", "only a plain path"),
            ("vendor/acme/rules.neon", "phpstan-strict-rules"),
            ("gone.neon", "gone.neon"),
        ] {
            case.write("phpstan.neon", &format!("includes: [{include}]\n"));
            let failed = phpstan();
            assert!(!failed.status.success(), "{include} builds");
            for want in [include, reason] {
                assert!(
                    failed.combined().contains(want),
                    "no {want}:\n{}",
                    failed.combined()
                );
            }
        }

        let owned = "config/detekt/detekt.yml,detekt.yml";
        let baselines: [(&str, &str, &[&str]); 5] = [
            ("no config and no baseline", "", &[]),
            (
                "config/detekt/baseline.xml",
                "",
                &[
                    ".cache/dx/config/detekt/base.yml",
                    "config/detekt/baseline.xml",
                ],
            ),
            (
                "detekt.yml",
                owned,
                &["config/detekt/baseline.xml", "detekt.yml"],
            ),
            (
                "config/detekt/detekt.yml",
                owned,
                &["config/detekt/baseline.xml", "config/detekt/detekt.yml"],
            ),
            (
                "detekt-baseline.xml",
                owned,
                &["config/detekt/detekt.yml", "detekt-baseline.xml"],
            ),
        ];
        for (added, configs, want) in baselines {
            if !want.is_empty() {
                case.write(added, "");
            }
            let listing = format!("--repo_env=DX_CONFIGS={configs}");
            let targets = case.bazel(&["query", FAMILIES, &listing, "@dx_workspace//:all"]);
            assert!(targets.status.success(), "{added}:\n{}", targets.combined());
            let binds = targets
                .stdout
                .lines()
                .any(|line| line.ends_with("//:detekt"));
            assert_eq!(binds, !want.is_empty(), "{added}");
            if binds {
                let files = bound(&case, &listing, "detekt", added);
                assert_eq!(files, set(want), "{added}");
            }
        }

        for (tool, root, shipped) in [
            (
                "eslint",
                "eslint.config.mjs",
                &["eslint.config.mjs", ".cache/dx/config/eslint/base.mjs"][..],
            ),
            (
                "stylelint",
                ".stylelintrc.json",
                &[".cache/dx/config/stylelint/base.json"],
            ),
        ] {
            let suppressions = format!("{tool}-suppressions.json");
            case.write(&suppressions, "{}\n");
            for (configs, files) in [("", shipped), (root, &[root])] {
                if !configs.is_empty() {
                    case.write(configs, "{}\n");
                }
                let listing = format!("--repo_env=DX_CONFIGS={configs}");
                let want = [files, &[suppressions.as_str()]].concat();
                assert_eq!(
                    bound(&case, &listing, tool, "suppressions"),
                    set(&want),
                    "{tool}: {configs}"
                );
            }
        }

        for (tool, config, ignores) in [
            (
                "ansible_lint",
                ".config/ansible-lint.yaml",
                &[".config/ansible-lint-ignore.txt", ".ansible-lint-ignore"][..],
            ),
            (
                "redocly",
                "redocly.yaml",
                &[".redocly.lint-ignore.yaml"][..],
            ),
        ] {
            case.write(config, "");
            let listing = format!("--repo_env=DX_CONFIGS={config}");
            assert_eq!(
                bound(&case, &listing, tool, config),
                set(&[config]),
                "{tool}"
            );
            for ignore in ignores {
                case.write(ignore, "");
                let files = bound(&case, &listing, tool, ignore);
                assert_eq!(files, set(&[config, ignore]), "{ignore}");
            }
        }

        let chains: [(&str, &str, Files<'_>); 3] = [
            (
                "phpcs",
                "phpcs.xml.dist",
                &[
                    (
                        "phpcs.xml.dist",
                        "<ruleset><rule ref=\"cs/Acme\"/><rule ref=\"PSR12\"/></ruleset>\n",
                    ),
                    (
                        "cs/Acme/ruleset.xml",
                        "<ruleset><rule ref=\"../more.xml\"/></ruleset>\n",
                    ),
                    ("cs/Acme/Sniffs/Names/NoTempSniff.php", "<?php\n"),
                    (
                        "cs/more.xml",
                        "<ruleset><rule ref=\"cs/one/OneSniff.php\"/></ruleset>\n",
                    ),
                    ("cs/one/OneSniff.php", "<?php // <rule ref=\"no.xml\"/>\n"),
                    ("cs/Sniffs/Names/BesideSniff.php", "<?php\n"),
                ],
            ),
            (
                "selene",
                "selene.toml",
                &[
                    ("selene.toml", "std = \"lua54+std/acme+luau\"\n"),
                    ("std/acme.yml", "base: own+lua51\n"),
                    ("own.toml", "[selene]\nbase = \"more\"\n"),
                    ("more.yaml", "globals: {}\n"),
                    ("luau.yml", "globals: {}\n"),
                ],
            ),
            (
                "swiftlint",
                ".swiftlint.yml",
                &[
                    (".swiftlint.yml", "child_config: lint/child.yml\n"),
                    ("lint/child.yml", "child_config: more.yml\n"),
                    ("lint/more.yml", "baseline: baseline.json\n"),
                    ("lint/baseline.json", "[]\n"),
                ],
            ),
        ];
        for (tool, root, files) in chains {
            let listing = format!("--repo_env=DX_CONFIGS={root}");
            let target = format!("@dx_workspace//:{tool}");
            for (path, text) in files {
                case.write(path, text);
            }
            let want: Vec<&str> = files.iter().map(|(path, _)| *path).collect();
            assert_eq!(bound(&case, &listing, tool, root), set(&want), "{tool}");
            let built = case.bazel(&["build", FAMILIES, &listing, &target]);
            assert!(built.status.success(), "{tool}:\n{}", built.combined());
        }

        case.write(
            "cs/code.xml",
            "<ruleset><autoload>a.php</autoload></ruleset>\n",
        );
        for (tool, root, text, want) in [
            (
                "credo",
                ".credo.exs",
                "%{configs: [%{name: \"default\", requires: [\"./checks/a.ex\"]}]}\n",
                ".credo.exs: remove `requires`",
            ),
            (
                "phpcs",
                "phpcs.xml",
                "<ruleset><rule ref=\"vendor/acme\"/></ruleset>\n",
                "`vendor/acme` cannot be bound: no such file or directory",
            ),
            (
                "phpcs",
                "phpcs.xml",
                "<ruleset><rule ref=\"./cs/code.xml\"/></ruleset>\n",
                "cs/code.xml: remove `<autoload>`",
            ),
            (
                "selene",
                "selene.toml",
                "std = \"roblox\"\n",
                "no roblox.toml, roblox.yml or roblox.yaml",
            ),
        ] {
            case.write(root, text);
            let listing = format!("--repo_env=DX_CONFIGS={root}");
            let target = format!("@dx_workspace//:{tool}");
            let refused = case.bazel(&["build", FAMILIES, &listing, &target]);
            assert!(!refused.status.success(), "{tool} builds with {text}");
            assert!(
                refused.combined().contains(want),
                "no {want}:\n{}",
                refused.combined()
            );
        }

        for (tool, file) in [
            ("actionlint", ".github/actionlint.yml"),
            ("cfn_lint", ".cfnlintrc.yml"),
            ("clang_format", "_clang-format"),
            ("clang_tidy", ".clang-tidy"),
            ("credo", ".credo.exs"),
            ("credo", "config/.credo.exs"),
            ("csharpier", ".csharpierrc.yml"),
            ("elvis", "elvis.config"),
            ("fortitude", ".fortitude.toml"),
            ("fsharplint", "fsharplint.json"),
            ("gplint", ".gplintrc"),
            ("hadolint", ".hadolint.yml"),
            ("julialint", "JuliaLint.toml"),
            ("latexindent", ".latexindent.yaml"),
            ("luals", ".luarc.json"),
            ("luals", ".luarc.jsonc"),
            ("perlcritic", ".perlcriticrc"),
            ("phpcs", ".phpcs.xml"),
            ("prettier", ".prettierrc"),
            ("prettier", ".prettierrc.toml"),
            ("qmlformat", ".qmlformat.ini"),
            ("qmllint", ".qmllint.ini"),
            ("scalafix", ".scalafix.conf"),
            ("selene", "selene.toml"),
            ("stylua", ".stylua.toml"),
            ("swift_format", ".swift-format"),
            ("swift_lint", ".swift-format"),
            ("swiftlint", ".swiftlint.yml"),
            ("tflint", ".tflint.hcl"),
            ("tflint", ".tflint.json"),
            ("ty", "ty.toml"),
            ("typos", "_typos.toml"),
            ("yamlfmt", ".yamlfmt"),
            ("yamlfmt", ".yamlfmt.yaml"),
            ("yamlfmt", ".yamlfmt.yml"),
            ("yamlfmt", "yamlfmt.yaml"),
            ("yamlfmt", "yamlfmt.yml"),
            ("yamllint", ".yamllint.yaml"),
            ("yamllint", ".yamllint.yml"),
        ] {
            case.write(file, "");
            let listing = format!("--repo_env=DX_CONFIGS={file}");
            assert_eq!(bound(&case, &listing, tool, file), set(&[file]), "{tool}");
        }

        let made = set(&[".cache/dx/config/biome/base.json", "biome.json"]);
        let unowned = "--repo_env=DX_CONFIGS=";
        assert_eq!(
            bound(&case, unowned, "biome", "no biome config"),
            made,
            "biome matches paths from the folder of its root config"
        );
        let unowned_build = case.bazel(&["build", FAMILIES, unowned, "@dx_workspace//:biome"]);
        assert!(
            unowned_build.status.success(),
            "{}",
            unowned_build.combined()
        );
        assert!(
            !case.root().join("biome.json").exists(),
            "biome.json is written in the workspace"
        );

        let configs = "--repo_env=DX_CONFIGS=web/biome.json";
        case.write("web/biome.json", "{}\n");
        let unbound = nested_files(&case, configs, "biome", "a second root config");
        assert_eq!(unbound, set(&["biome_unbound_0", "web/biome.json"]));
        let second = case.bazel(&[
            "build",
            FAMILIES,
            configs,
            "@dx_workspace//:biome_unbound_0",
        ]);
        assert!(!second.status.success(), "a second root config builds");
        assert!(
            second
                .combined()
                .contains("web/biome.json: add `\"root\": false`"),
            "{}",
            second.combined()
        );
        case.write("web/biome.json", "{\"root\": false}\n");
        let fixed = nested_files(&case, configs, "biome", "a config that is no root");
        assert_eq!(fixed, set(&["web/biome.json"]));

        let with_tidy = "--repo_env=DX_CONFIGS=web/.clang-tidy";
        case.write(
            "web/.clang-tidy",
            "Checks: '-*'\nInheritParentConfig: true\n",
        );
        let refused = nested_files(&case, with_tidy, "clang_tidy", "a refused setting");
        assert_eq!(refused, set(&["clang_tidy_unbound_0", "web/.clang-tidy"]));
        let inherits = case.bazel(&[
            "build",
            FAMILIES,
            with_tidy,
            "@dx_workspace//:clang_tidy_unbound_0",
        ]);
        assert!(!inherits.status.success(), "a refused setting builds");
        assert!(
            inherits
                .combined()
                .contains("web/.clang-tidy: remove `InheritParentConfig: true`"),
            "{}",
            inherits.combined()
        );
        case.write("web/.clang-tidy", "Checks: '-*'\n");
        let alone = nested_files(&case, with_tidy, "clang_tidy", "a config that stands alone");
        assert_eq!(alone, set(&["web/.clang-tidy"]));

        for (path, text) in [
            ("selene.toml", "std = \"both\"\n"),
            ("both.toml", ""),
            ("root.yml", ""),
            ("web/selene.toml", "std = \"both+root\"\n"),
            ("web/both.yml", ""),
        ] {
            case.write(path, text);
        }
        let with_selene = "--repo_env=DX_CONFIGS=selene.toml,web/selene.toml";
        assert_eq!(
            nested_files(&case, with_selene, "selene", "libraries at the root"),
            set(&["root.yml", "web/both.yml", "web/selene.toml"])
        );

        for folder in ["", "web/"] {
            case.write(format!("{folder}redocly.yaml"), "");
            case.write(format!("{folder}.redocly.lint-ignore.yaml"), "");
        }
        let with_redocly = "--repo_env=DX_CONFIGS=redocly.yaml,web/redocly.yaml";
        let ignored = nested_files(&case, with_redocly, "redocly", "an ignore file in a folder");
        assert_eq!(
            ignored,
            set(&["web/.redocly.lint-ignore.yaml", "web/redocly.yaml"])
        );

        let links = |folder: &str, package: &str| {
            case.write(
                format!("{folder}package.json"),
                &format!(
                    "{{\"devDependencies\": {{\"eslint\": \"10.0.0\", \"{package}\": \"1.0.0\"}}}}"
                ),
            );
            case.write(
                format!("{folder}BUILD.bazel"),
                &format!("filegroup(name = \"node_modules/{package}\", visibility = [\"//visibility:public\"])\n"),
            );
        };
        links("", "eslint-plugin-acme");
        case.write("web/BUILD.bazel", "");
        case.write(
            "eslint.config.mjs",
            "import \"eslint\";\nimport \"./tools/shared.mjs\";\nimport \"unlisted\";\n",
        );
        case.write("tools/shared.mjs", "import \"eslint-plugin-acme\";\n");
        case.write("web/eslint.config.mjs", "import \"@acme/eslint-plugin\";\n");
        let with_eslint = "--repo_env=DX_CONFIGS=eslint.config.mjs,web/eslint.config.mjs";
        let packages = || {
            let labels = case.bazel(&[
                "query",
                FAMILIES,
                with_eslint,
                "labels(packages, @dx_workspace//:eslint)",
            ]);
            assert!(labels.status.success(), "{}", labels.combined());
            labels
                .stdout
                .lines()
                .map(str::to_owned)
                .collect::<BTreeSet<_>>()
        };
        assert_eq!(packages(), set(&["//:node_modules/eslint-plugin-acme"]));
        links("web/", "@acme/eslint-plugin");
        assert_eq!(
            packages(),
            set(&[
                "//:node_modules/eslint-plugin-acme",
                "//web:node_modules/@acme/eslint-plugin",
            ]),
            "a package that was added later"
        );
        links("web/", "eslint");
        case.write("web/eslint.config.mjs", "import \"eslint/config\";\n");
        assert_eq!(
            packages(),
            set(&[
                "//:node_modules/eslint-plugin-acme",
                "//web:node_modules/eslint",
            ]),
            "a package that rules_dx ships and the user links"
        );

        let dart = || {
            let labels = case.bazel(&[
                "query",
                "--repo_env=DX_FAMILIES=dart",
                "--repo_env=DX_CONFIGS=analysis_options.yaml",
                "--output=label_kind",
                "deps(@dx_workspace//:dart, 1)",
            ]);
            assert!(labels.status.success(), "{}", labels.combined());
            labels.stdout
        };
        case.write(
            "analysis_options.yaml",
            "include: package:lints/core.yaml\n",
        );
        case.write("BUILD.bazel", "");
        let plain = dart();
        assert!(plain.contains("dx_tool_config rule "), "{plain}");
        case.write(
            "BUILD.bazel",
            "load(\"//core:defs.bzl\", dart_config = \"dx_tool_config\")\n\ndart_config(\n    name = \"options\",\n    src = \"analysis_options.yaml\",\n    tool = \"dart\",\n    visibility = [\"//visibility:public\"],\n)\n",
        );
        let wrapped = dart();
        assert!(
            wrapped
                .lines()
                .any(|line| line == "dx_tool_config rule //:options"),
            "a config that a target wraps later: {wrapped}"
        );

        let clippy = |listed: &str| {
            let listing = format!("--repo_env=DX_CONFIGS={listed}");
            let rust = "--repo_env=DX_FAMILIES=rust";
            let target = "@dx_workspace//:nested_clippy_configs";
            let labels = case.bazel(&["query", rust, &listing, &format!("labels(srcs, {target})")]);
            assert!(labels.status.success(), "{}", labels.combined());
            let files = labels
                .stdout
                .lines()
                .filter_map(|line| line.split_once("dx_workspace//:"))
                .map(|(_, path)| path.to_owned())
                .collect::<BTreeSet<_>>();
            (files, case.bazel(&["build", rust, &listing, target]))
        };
        case.write("web/clippy.toml", "");
        let (files, built) = clippy("gone/clippy.toml,web/.clippy.toml,web/clippy.toml");
        assert_eq!(files, set(&["web/clippy.toml"]));
        assert!(built.status.success(), "{}", built.combined());
        #[cfg(unix)]
        {
            let link = case.root().join("web/.clippy.toml");
            std::os::unix::fs::symlink("missing.toml", link).expect("a link that leads nowhere");
            let (bound, broken) = clippy("web/.clippy.toml,web/clippy.toml");
            assert_eq!(bound, set(&["web/.clippy.toml"]), "no fallback");
            assert!(
                !broken.status.success(),
                "a config that cannot be read builds"
            );
            assert!(
                broken.combined().contains("web/.clippy.toml"),
                "{}",
                broken.combined()
            );
        }

        case.write("off_tools/BUILD.bazel", OFF_TOOLS_BUILD);
        let off_tools: [(&str, &[&str]); 4] = [
            ("go", &["tool_ast_grep", "tool_tombi"]),
            ("css,go", &["tool_tombi"]),
            ("go,toml", &["tool_ast_grep"]),
            ("css,go,toml", &[]),
        ];
        for (families, want) in off_tools {
            let listed = format!("--repo_env=DX_FAMILIES={families}");
            let flags = case.bazel(&[
                "query",
                &listed,
                "--repo_env=DX_CONFIGS=",
                "//off_tools:all",
            ]);
            assert!(flags.status.success(), "{families}:\n{}", flags.combined());
            let off = flags
                .stdout
                .lines()
                .filter_map(|line| line.strip_prefix("//off_tools:"))
                .filter(|flag| ["tool_ast_grep", "tool_tombi"].contains(flag))
                .map(str::to_owned)
                .collect::<BTreeSet<_>>();
            assert_eq!(off, set(want), "{families}: tools that are off");
        }

        let tag = "dx.tools(language = \"pythn\")\n";
        case.write("MODULE.bazel", &format!("{MODULE}{tag}"));
        let bad = case.bazel(&["build", FAMILIES, "@dx_workspace//:vale"]);
        let place = format!("MODULE.bazel:{}:", MODULE.lines().count() + 1);
        assert!(!bad.status.success(), "a bad tag builds");
        for want in [place.as_str(), "unknown language `pythn`; choose from"] {
            assert!(
                bad.combined().contains(want),
                "no `{want}`:\n{}",
                bad.combined()
            );
        }
    }
}
