#[cfg(test)]
mod tests {
    use dx_testing::{env_file, path_text, run_command, write};
    use quality_adapter::parsers::sarif::parse_sarif;
    use quality_adapter::suppression_guard::{
        MARKERS, bans_ignores, suppression_guard, without_reasoned,
    };
    use quality_commands::commands::{AST_GREP_GLOBS, ast_grep_check};
    use quality_finding::ColumnEncoding;
    use quality_finding::common::FileFinding;
    use std::collections::BTreeSet;
    use std::process::Command;

    struct Case {
        name: &'static str,
        text: &'static str,
        want: &'static [(u64, &'static str)],
    }

    const CASES: &[Case] = &[
        Case {
            name: "noqa.py",
            text: "x = 1  # noqa: E501\n",
            want: &[(1, "ruff_suppression")],
        },
        Case {
            name: "string.py",
            text: "s = \"# noqa\"\n# a plain note\n",
            want: &[],
        },
        Case {
            name: "stub.pyi",
            text: "def f() -> int: ...  # noqa: F821\n",
            want: &[(1, "ruff_suppression")],
        },
        Case {
            name: "cop.rb",
            text: "x = 1 # rubocop:disable Style/Foo\n",
            want: &[(1, "rubocop_suppression")],
        },
        Case {
            name: "both.ts",
            text: "// eslint-disable-next-line\nconst a = 1;\n/* biome-ignore lint: x */\nconst b = 2;\n",
            want: &[(1, "eslint_suppression"), (3, "biome_suppression")],
        },
        Case {
            name: "view.tsx",
            text: "const a = <b />; // eslint-disable-line\n",
            want: &[(1, "eslint_suppression")],
        },
        Case {
            name: "plain.mjs",
            text: "const a = \"eslint-disable\";\n",
            want: &[],
        },
        Case {
            name: "style.css",
            text: "a { color: red; } /* stylelint-disable */\n",
            want: &[(1, "stylelint_suppression")],
        },
        Case {
            name: "data.json",
            text: "{\n  // biome-ignore lint: x\n  \"a\": 1\n}\n",
            want: &[(2, "biome_suppression")],
        },
        Case {
            name: "skips_test.cc",
            text: "TEST(S, DISABLED_a) {}\nTEST_F(S, b) {\n  GTEST_SKIP();\n  GTEST_SKIP() << \"no GPU\";\n  SKIP();\n  SKIP(\"no GPU\");\n}\nTEST_CASE(\"c\", \"[.slow]\") {}\nTEST_CASE(\"d\", \"[a][!mayfail]\") {}\nTEST_CASE(\"e\" * doctest::skip()) {}\nTEST_CASE(\"f\" * doctest::skip(false)) {}\nTEST_CASE(\"g\", \"[a.b]\") {}\n",
            want: &[
                (1, "skipped_test"),
                (3, "skipped_test"),
                (5, "skipped_test"),
                (8, "skipped_test"),
                (9, "skipped_test"),
                (10, "skipped_test"),
            ],
        },
        Case {
            name: "reasoned_test.cc",
            text: "// broken on arm64\nTEST(S, DISABLED_a) {}\nTEST_F(S, b) {\n  // no GPU\n  GTEST_SKIP();\n  // no GPU\n  if (x) SKIP();\n}\n// slow\nTEST_CASE(\"c\", \"[.slow]\") {}\n",
            want: &[],
        },
        Case {
            name: "SkipsTest.java",
            text: "class A {\n  @Ignore\n  void a() {}\n\n  @Test\n  @org.junit.jupiter.api.Disabled()\n  void b() {}\n\n  @Ignore(\"slow\")\n  void c() {}\n\n  // needs a GPU\n  @Ignore\n  void d() {}\n\n  @Test\n  // needs a GPU\n  @Disabled\n  void e() {}\n}\n",
            want: &[(2, "skipped_test"), (6, "skipped_test")],
        },
        Case {
            name: "SkipsTest.kt",
            text: "// flaky upstream\n@Ignore\nclass A\n\nclass B {\n    @Ignore\n    fun a() {}\n\n    @Disabled(\"slow\")\n    fun b() {}\n\n    // needs a GPU\n    @Ignore\n    fun c() {}\n}\n",
            want: &[(6, "skipped_test")],
        },
        Case {
            name: "BUILD",
            text: "cc_library(copts = [\"-w\"], args = [\"-w\"])\ncc_library(cxxopts = [\"-Wall\", \"-Wno-unused\"])\n",
            want: &[(1, "disabled_warning"), (2, "disabled_warning")],
        },
        Case {
            name: "BUILD.bazel",
            text: "cc_library(\n    # vendored headers\n    copts = [\"-w\"],\n)\ncc_library(\n    conlyopts = [\n        # vendored headers\n        \"-Wno-unused\",\n    ],\n)\nstruct(\n    # vendored headers\n    copts = joined(\"+\", [\"-w\"]),\n)\n",
            want: &[],
        },
        Case {
            name: "msvc.cc",
            text: "#pragma warning(disable : 4996)\n#pragma warning(suppress: 4100)\n#pragma warning(disable : 4996) // the CRT deprecates it\n#pragma warning(push)\n",
            want: &[
                (1, "clang_syntax_suppression"),
                (2, "clang_syntax_suppression"),
                (3, "clang_syntax_suppression"),
            ],
        },
        Case {
            name: "page.vue",
            text: "<!-- eslint-disable -->\n<template></template>\n",
            want: &[],
        },
    ];

    const SAMPLES: &[(&str, &str, &str, &str)] = &[
        (
            "ansible_lint_suppression",
            "yaml",
            "a.yml",
            "- hosts: all # noqa: name\n",
        ),
        (
            "biome_suppression",
            "css",
            "a.css",
            "/* biome-ignore lint: x */\n",
        ),
        (
            "biome_suppression",
            "javascript",
            "a.js",
            "// biome-ignore lint: x\n",
        ),
        (
            "biome_suppression",
            "json",
            "a.json",
            "{} // biome-ignore lint: x\n",
        ),
        (
            "biome_suppression",
            "tsx",
            "a.tsx",
            "// biome-ignore lint: x\n",
        ),
        (
            "biome_suppression",
            "typescript",
            "a.ts",
            "// biome-ignore lint: x\n",
        ),
        (
            "buildifier_suppression",
            "python",
            "a.bzl",
            "x = 1 # Buildifier: disable=x\n",
        ),
        (
            "clang_syntax_suppression",
            "c",
            "a.c",
            "#pragma GCC diagnostic ignored \"-Wall\"\n",
        ),
        (
            "clang_syntax_suppression",
            "cpp",
            "a.cc",
            "#  pragma clang diagnostic ignored \"-Wall\"\n",
        ),
        ("clang_tidy_suppression", "c", "a.c", "int a; // NOLINT\n"),
        (
            "clang_tidy_suppression",
            "cpp",
            "a.cc",
            "int a; // NOLINT(x)\n",
        ),
        (
            "credo_suppression",
            "elixir",
            "a.ex",
            "# credo:disable-for-this-file\n",
        ),
        (
            "csc_suppression",
            "csharp",
            "A.cs",
            "#pragma warning disable CS0168\nclass A {}\n",
        ),
        (
            "deadnix_suppression",
            "nix",
            "a.nix",
            "# deadnix: skip\n{ }\n",
        ),
        (
            "dialyzer_suppression",
            "elixir",
            "a.ex",
            "defmodule A do\n  @dialyzer {:nowarn_function, a: 0}\nend\n",
        ),
        (
            "disabled_warning",
            "python",
            "BUILD",
            "cc_library(copts = [\"-w\"])\n",
        ),
        (
            "elixirc_suppression",
            "elixir",
            "a.ex",
            "defmodule A do\n  @compile {:nowarn_unused_function, a: 0}\nend\n",
        ),
        (
            "eslint_suppression",
            "javascript",
            "a.js",
            "// eslint-disable-line\n",
        ),
        (
            "eslint_suppression",
            "tsx",
            "a.tsx",
            "// eslint-disable-line\n",
        ),
        (
            "eslint_suppression",
            "typescript",
            "a.ts",
            "// eslint-disable-line\n",
        ),
        (
            "ghc_suppression",
            "haskell",
            "A.hs",
            "{-# OPTIONS_GHC -Wall -Wno-orphans #-}\nmodule A where\n",
        ),
        (
            "hlint_suppression",
            "haskell",
            "A.hs",
            "module A where\n-- HLINT ignore\n",
        ),
        (
            "javac_suppression",
            "java",
            "A.java",
            "@SuppressWarnings(\"unchecked\")\nclass A {}\n",
        ),
        (
            "kotlinc_suppression",
            "kotlin",
            "A.kt",
            "@Suppress(\"detekt:MagicNumber\")\nclass A\n",
        ),
        (
            "luals_suppression",
            "lua",
            "a.lua",
            "---@diagnostic disable: undefined-global\n",
        ),
        (
            "luals_suppression",
            "lua",
            "a.lua",
            "--[[@diagnostic disable: undefined-global]]\n",
        ),
        (
            "nvcc_syntax_suppression",
            "cpp",
            "a.cu",
            "#pragma nv_diag_suppress 177\n",
        ),
        (
            "phpcs_suppression",
            "php",
            "a.php",
            "<?php\n$a = 1; // Phpcs:Ignore\n",
        ),
        ("pmd_suppression", "java", "A.java", "class A {} // NOPMD\n"),
        (
            "roslyn_suppression",
            "csharp",
            "A.cs",
            "[SuppressMessage(\"a\", \"b\")]\nclass A {}\n",
        ),
        (
            "rubocop_suppression",
            "ruby",
            "a.rb",
            "a = 1 # rubocop:disable Style/Foo\n",
        ),
        (
            "ruff_suppression",
            "python",
            "a.py",
            "a = 1  # noqa: E501\n",
        ),
        (
            "scalac_suppression",
            "scala",
            "A.scala",
            "@nowarn class A\n",
        ),
        (
            "scalafix_suppression",
            "scala",
            "A.scala",
            "class A // scalafix:ok\n",
        ),
        (
            "selene_suppression",
            "lua",
            "a.lua",
            "--selene : allow (unused_variable)\n",
        ),
        (
            "shellcheck_suppression",
            "bash",
            "a.sh",
            "#shellcheck shell=bash disable=SC2086\necho $1\n",
        ),
        (
            "skipped_test",
            "cpp",
            "a_test.cc",
            "TEST(S, DISABLED_a) {}\n",
        ),
        (
            "skipped_test",
            "java",
            "ATest.java",
            "class A {\n  @Ignore\n  void a() {}\n}\n",
        ),
        (
            "skipped_test",
            "kotlin",
            "ATest.kt",
            "class A {\n    @Ignore\n    fun a() {}\n}\n",
        ),
        (
            "spotbugs_suppression",
            "java",
            "A.java",
            "@edu.umd.cs.findbugs.annotations.SuppressFBWarnings(\"X\")\nclass A {}\n",
        ),
        (
            "stylelint_suppression",
            "css",
            "a.scss",
            "/* stylelint-disable */\n",
        ),
        (
            "swiftc_suppression",
            "swift",
            "a.swift",
            "@diagnose(DeprecatedDeclaration, as: ignored)\nfunc a() {}\n",
        ),
        (
            "swiftlint_suppression",
            "swift",
            "a.swift",
            "// swiftlint:disable:next force_cast\nlet a = 1\n",
        ),
        (
            "swift_lint_suppression",
            "swift",
            "a.swift",
            "// swift-format-ignore\nlet a = 1\n",
        ),
        (
            "ty_suppression",
            "python",
            "a.py",
            "a: int = \"\"  # ty: ignore[invalid-assignment]\n",
        ),
        (
            "tflint_suppression",
            "hcl",
            "a.tf",
            "# tflint-ignore: terraform_required_version\n",
        ),
        (
            "trivy_config_suppression",
            "hcl",
            "a.tf",
            "# trivy:ignore:AVD-AWS-0086\n",
        ),
        (
            "trivy_config_suppression",
            "yaml",
            "a.yaml",
            "a: 1 # tfsec:ignore:x\n",
        ),
        (
            "yamllint_suppression",
            "yaml",
            "a.yaml",
            "a: 1 # yamllint disable-line\n",
        ),
        (
            "zizmor_suppression",
            "yaml",
            "a.yml",
            "on: push # zizmor: ignore[x]\n",
        ),
    ];

    const QUOTED: &[(&str, &str)] = &[
        ("a.kt", "val a = \"@Suppress\"\n"),
        ("a.sh", "cat <<EOF\n# shellcheck disable=SC2086\nEOF\n"),
        ("a.yaml", "a: \"# noqa\"\n"),
        ("a.lua", "local a = \"-- selene: allow(x)\"\n"),
        ("A.java", "class A { String a = \"@SuppressWarnings\"; }\n"),
        ("a.c", "char *a = \"#pragma GCC diagnostic ignored\";\n"),
        ("a.ex", "a = \"@dialyzer\"\n"),
    ];

    const PACKS: [&str; 2] = ["PACK", "BAN"];

    fn findings(pack: &str, name: &str, text: &str) -> Vec<FileFinding> {
        let scratch = dx_test_scratch::tempdir("dx-ast-grep-pack-");
        let file = scratch.path().join(name);
        write(&file, text);
        let shown = path_text(&file);
        let globs = scratch.path().join("globs.yml");
        write(&globs, AST_GREP_GLOBS);
        let invocation = ast_grep_check(
            &env_file("AST_GREP"),
            &[file.as_path()],
            &env_file(pack),
            &globs,
        );
        let (program, args) = invocation.argv.split_first().expect("program");
        let out = run_command(Command::new(program).args(args).current_dir(scratch.path()))
            .expect("run ast-grep");
        let code = out.status.code();
        let found = parse_sarif(
            "ast_grep",
            out.stdout.as_bytes(),
            code,
            &[&shown],
            ColumnEncoding::Scalars,
        )
        .unwrap_or_else(|error| panic!("{name}: ast-grep SARIF does not parse: {error:?}"));
        assert_eq!(code, Some(i32::from(!found.is_empty())), "{name}: {out:?}");
        found
    }

    fn scan(pack: &str, name: &str, text: &str) -> Vec<(u64, String)> {
        let mut got: Vec<(u64, String)> = findings(pack, name, text)
            .into_iter()
            .map(|hit| (hit.finding.start.line, hit.finding.rule_id))
            .collect();
        got.sort_unstable();
        got
    }

    #[test]
    fn the_pack_flags_each_suppression_comment_and_nothing_else() {
        for Case { name, text, want } in CASES {
            for pack in PACKS {
                let got = scan(pack, name, text);
                let got: Vec<(u64, &str)> = got.iter().map(|hit| (hit.0, hit.1.as_str())).collect();
                assert_eq!(got, *want, "{pack}: {name}");
            }
        }
    }

    fn rules(pack: &str) -> BTreeSet<(String, String)> {
        std::fs::read_to_string(env_file(pack))
            .expect("read the pack")
            .split("---\n")
            .filter(|document| !document.is_empty())
            .map(|document| {
                let rule: yaml_serde::Value =
                    yaml_serde::from_str(document).expect("the pack is YAML");
                let text = |key: &str| rule[key].as_str().expect("a string").to_owned();
                (text("id"), text("language"))
            })
            .collect()
    }

    #[test]
    fn every_rule_of_the_packs_finds_its_marker() {
        let sampled: BTreeSet<(String, String)> = SAMPLES
            .iter()
            .map(|&(rule, language, ..)| (rule.to_owned(), language.to_owned()))
            .collect();
        for pack in PACKS {
            for (rule, _, name, text) in SAMPLES {
                let got: BTreeSet<String> = scan(pack, name, text)
                    .into_iter()
                    .map(|hit| hit.1)
                    .collect();
                assert!(got.contains(*rule), "{pack}: {name}: {text}: {got:?}");
            }
            assert_eq!(rules(pack), sampled, "{pack}");
        }
    }

    #[test]
    fn only_the_ban_pack_bans_every_ignore() {
        for (pack, banned) in [("PACK", false), ("BAN", true)] {
            let text = std::fs::read_to_string(env_file(pack)).expect("read the pack");
            assert_eq!(bans_ignores(&text), Ok(banned), "{pack}");
        }
    }

    #[test]
    fn a_blanket_ignore_that_the_linter_reports_is_only_in_the_ban_pack() {
        for (rule, name, text) in [
            ("ruff_suppression", "a.py", "import os  # noqa\n"),
            (
                "ruff_suppression",
                "a.py",
                "import os  # NOQA F401 a reason\n",
            ),
            ("ruff_suppression", "a.py", "# ruff: noqa\n"),
            ("ty_suppression", "a.py", "a: int = \"\"  # ty: ignore\n"),
        ] {
            assert_eq!(scan("PACK", name, text), [], "{text}");
            assert_eq!(scan("BAN", name, text), [(1, rule.to_owned())], "{text}");
        }
    }

    const CODES: &[(&str, &str)] = &[
        ("ansible_lint_suppression", "no-changed-when"),
        ("bicep_suppression", "no-unused-params"),
        ("buildifier_suppression", "unused-variable"),
        ("chktex_suppression", "8"),
        ("clang_syntax_suppression", "-Wunused-variable"),
        ("clang_tidy_suppression", "bugprone-branch-clone"),
        ("cmakelint_suppression", "linelength"),
        ("credo_suppression", "Credo.Check.Warning.IoInspect"),
        ("csc_suppression", "CS0168"),
        ("deadnix_suppression", ""),
        ("djlint_suppression", "H006"),
        ("dialyzer_suppression", "no_match"),
        (
            "dscanner_suppression",
            "dscanner.style.phobos_naming_convention",
        ),
        ("elixirc_suppression", "a: 0"),
        ("elvis_suppression", "no_tabs"),
        ("erlc_suppression", "unused_vars"),
        ("eslint_suppression", "no-var"),
        ("fortitude_suppression", "C001"),
        ("fsc_suppression", "40"),
        ("fsharplint_suppression", "RedundantNewKeyword"),
        ("ghc_suppression", "orphans"),
        ("graphql_eslint_suppression", "no-anonymous-operations"),
        ("hlint_suppression", "Use head"),
        ("javac_suppression", "unchecked"),
        ("kotlinc_suppression", "MagicNumber"),
        ("luals_suppression", "unused-local"),
        ("nvcc_syntax_suppression", "177"),
        ("ocaml_suppression", "32"),
        ("phpcs_suppression", "PSR12.Files.FileHeader"),
        ("pkl_lsp_suppression", "UnusedLocal"),
        ("pmd_suppression", ""),
        ("qmllint_suppression", "unqualified"),
        ("regal_suppression", "todo-comment"),
        ("roslyn_suppression", "CA1822"),
        ("ruff_suppression", "F401"),
        ("scalac_suppression", "deprecation"),
        ("scalafix_suppression", "DisableSyntax.var"),
        ("selene_suppression", "unused_variable"),
        ("shellcheck_suppression", "SC2086"),
        ("spotbugs_suppression", "NP_ALWAYS_NULL"),
        ("swift_lint_suppression", "NeverForceUnwrap"),
        ("swiftc_suppression", "DeprecatedDeclaration"),
        ("swiftlint_suppression", "force_cast"),
        ("tflint_suppression", "terraform_required_version"),
        ("tombi_suppression", "key-empty"),
        ("trivy_config_suppression", "DS002"),
        ("ty_suppression", "invalid-assignment"),
        ("yamllint_suppression", "truthy"),
        ("zizmor_suppression", "dangerous-triggers"),
    ];

    const AROUND: &[(&str, &str, &str)] = &[
        (".cs", "", "class A {}\n"),
        (".ex", "defmodule A do\n", "end\n"),
        (".hs", "", "module A where\n"),
        (".java", "", "class A {}\n"),
        (".kt", "", "class A\n"),
        (".php", "<?php\n", ""),
        (".sc", "", "class A\n"),
        (".swift", "", "func a() {}\n"),
    ];

    #[test]
    fn the_form_in_a_message_passes_when_it_is_filled_in() {
        let mut filled = BTreeSet::new();
        for markers in MARKERS {
            for form in markers.forms.iter().filter(|form| !form.reason.is_empty()) {
                let (_, code) = CODES
                    .iter()
                    .find(|codes| codes.0 == markers.rule)
                    .unwrap_or_else(|| panic!("{} needs a code to fill in", markers.rule));
                filled.extend([markers.rule]);
                let (_, template) = form.reasonless.split_once("Write: ").expect("a template");
                let suffix = form
                    .parsed
                    .iter()
                    .chain(form.unparsed)
                    .next()
                    .expect("a suffix");
                let name = format!("a{suffix}");
                let (_, before, after) = AROUND
                    .iter()
                    .find(|around| around.0 == *suffix)
                    .unwrap_or(&("", "", ""));
                for (reason, message) in [
                    ("the plugin needs it", None),
                    ("", Some(form.reasonless)),
                    ("1.", Some(form.reasonless)),
                ] {
                    let comment = template
                        .replace(", then on the next line: ", "\n")
                        .replace("<rule>", code)
                        .replace("<reason>", reason);
                    let text = format!("{before}{comment}\n{after}");
                    let found = if form.parsed.is_empty() {
                        suppression_guard(&name, &text, false)
                    } else {
                        findings("PACK", &name, &text)
                    };
                    assert_eq!(found.len(), 1, "{text}");
                    let left: Vec<String> = found
                        .into_iter()
                        .filter_map(|entry| without_reasoned(entry, &text))
                        .map(|entry| entry.finding.message)
                        .collect();
                    let left: Vec<&str> = left.iter().map(String::as_str).collect();
                    assert_eq!(left, Vec::from_iter(message), "{text}");
                }
            }
        }
        assert_eq!(filled, CODES.iter().map(|codes| codes.0).collect());
    }

    #[test]
    fn a_marker_inside_a_string_is_no_finding() {
        for (name, text) in QUOTED {
            for pack in PACKS {
                assert_eq!(scan(pack, name, text), [], "{pack}: {name}: {text}");
            }
        }
    }
}
