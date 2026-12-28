"""The matrix cases of ast_grep: a file with a suppression marker for every class it checks, and what each tool does with an ignore that gives a reason."""

load(":runner_matrix_tests.bzl", "matrix_case")

visibility("private")

_SAMPLES = {
    "ansible": ("play.yml", "- hosts: all # noqa: name\n"),
    "astro": ("page.astro", "<!-- eslint-disable -->\n"),
    "bicep": ("main.bicep", "#disable-next-line no-unused-params\nparam a string\n"),
    "c": ("a.c", "int a; // NOLINT\n"),
    "cloudformation": ("stack.template", "# trivy:ignore:AVD-AWS-0086\nResources: {}\n"),
    "cmake": ("CMakeLists.txt", "# lint_cmake: -linelength\n"),
    "cpp": ("a.cc", "#pragma GCC diagnostic ignored \"-Wall\"\n"),
    "csharp": ("A.cs", "#pragma warning disable CS0168\nclass A {}\n"),
    "css": ("a.css", "/* stylelint-disable */\n"),
    "cuda": ("a.cuh", "#pragma nv_diag_suppress 177\n"),
    "d": ("a.d", "@(\"nolint(dscanner.style)\") int a;\n"),
    "dockerfile": ("Dockerfile", "# trivy:ignore:DS002\nFROM scratch\n"),
    "elixir": ("a.ex", "# credo:disable-for-this-file\n"),
    "erlang": ("a.erl", "-module(a).\n-elvis([{elvis_style, no_tabs, disable}]).\n"),
    "fortran": ("a.f90", "! allow(C001)\n"),
    "fsharp": ("a.fs", "#nowarn \"40\"\n"),
    "github_workflow": ("ci.yml", "on: push # zizmor: ignore[dangerous-triggers]\n"),
    "graphql": ("a.graphql", "# eslint-disable-next-line\n"),
    "haskell": ("A.hs", "{-# OPTIONS_GHC -Wall -Wno-orphans #-}\nmodule A where\n"),
    "helm": ("values.yaml", "a: 1 # trivy:ignore:KSV001\n"),
    "html_template": ("a.j2", "{# djlint:off #}\n"),
    "java": ("A.java", "@SuppressWarnings(\"unchecked\")\nclass A {}\n"),
    "javascript": ("a.js", "// eslint-disable-next-line\n"),
    "json": ("a.json", "{} // biome-ignore lint: x\n"),
    "jsonc": ("a.jsonc", "{} // biome-ignore lint: x\n"),
    "jsx": ("a.jsx", "// eslint-disable-next-line\n"),
    "jupyter": ("a.ipynb", "{\"cells\": [{\"cell_type\": \"code\", \"id\": \"a\", \"metadata\": {}, \"outputs\": [], \"source\": [\"import os  # noqa: F401\"]}], \"metadata\": {}, \"nbformat\": 4, \"nbformat_minor\": 5}\n"),
    "kotlin": ("A.kt", "@Suppress(\"unused\")\nclass A\n"),
    "kubernetes": ("pod.yaml", "kind: Pod # trivy:ignore:KSV001\n"),
    "latex": ("a.tex", "a -- b % chktex 8\n"),
    "less": ("a.less", "/* stylelint-disable */\n"),
    "lua": ("a.lua", "---@diagnostic disable: undefined-global\n-- selene: allow(unused_variable)\n"),
    "mdx": ("a.mdx", "{/* eslint-disable */}\n"),
    "nix": ("a.nix", "# deadnix: skip\n{ }\n"),
    "objc": ("a.m", "int a; // NOLINT\n"),
    "objcpp": ("a.mm", "int a; // NOLINT\n"),
    "ocaml": ("a.ml", "[@@@ocaml.warning \"-32\"]\n"),
    "php": ("a.php", "<?php\n$a = 1; // phpcs:ignore\n"),
    "pkl": ("a.pkl", "// noinspection Deprecated\nretries = 3\n"),
    "python": ("a.py", "import os  # noqa: F401\n"),
    "python_stub": ("a.pyi", "import os  # noqa: F401\n"),
    "qml": ("A.qml", "// qmllint disable\n"),
    "rego": ("a.rego", "package a\n# regal ignore:todo-comment\n"),
    "ruby": ("a.rb", "a = 1 # rubocop:disable Lint/UselessAssignment\n"),
    "scala": ("A.scala", "import scala.annotation.nowarn\n@nowarn class A\n"),
    "scss": ("a.scss", "/* stylelint-disable */\n"),
    "shell": ("a.sh", "# shellcheck disable=SC2086\necho $1\n"),
    "starlark": ("BUILD", "# buildifier: disable=unused-variable\n"),
    "svelte": ("a.svelte", "<!-- eslint-disable -->\n"),
    "swift": ("a.swift", "// swift-format-ignore\nlet a = 1\n"),
    "terraform": ("main.tf", "# tflint-ignore: terraform_required_version\n"),
    "toml": ("a.toml", "# tombi: lint.disabled = true\n"),
    "tsx": ("a.tsx", "// eslint-disable-next-line\n"),
    "typescript": ("a.ts", "// eslint-disable-next-line\n"),
    "vue": ("a.vue", "<!-- eslint-disable -->\n"),
    "yaml": ("a.yaml", "a: 1 # yamllint disable-line\n"),
}

def _path(class_id):
    return "matrix/suppressions/%s/%s" % (class_id, _SAMPLES[class_id][0])

_DOCSTRING = """def add(left: int, right: int) -> int:
    \"\"\"Add two numbers.

    Returns
    -------
    int
        The sum.
    \"\"\"  # noqa: DOC101, DOC103%s
    return left + right
"""

def _python(folder, name, text):
    return {"matrix/%s/%s.py" % (folder, name): "\"\"\"Matrix fixture.\"\"\"\n\n" + text}

def _ignores(folder, reason):
    return (
        _python(folder, "codes", "import os  # noqa: F401" + reason + "\n") |
        _python(folder, "docstring", "\n" + _DOCSTRING % reason) |
        _python(folder, "file", "# ruff: file-ignore[F401]" + reason + "\nimport os\n") |
        _python(folder, "line", "import os  # ruff: ignore[F401]" + reason + "\n") |
        _python(folder, "range", "# ruff: disable[F401]" + reason + "\nimport os\n# ruff: enable[F401]\n") |
        _type_ignores(folder, reason)
    )

def _type_ignores(folder, reason):
    return (
        _python(folder, "ty", "label: int = \"text\"  # ty: ignore[invalid-assignment]" + reason + "\n") |
        _python(folder, "ty_in_type", "label: int = \"text\"  # type: ignore[ty:invalid-assignment]" + reason + "\n")
    )

_REASON = " the plugin needs it"

_LINTERS = {
    "ast_grep": "@dx_tools//:ast_grep",
    "pydoclint": "//core/quality/tools/python:pydoclint",
    "ruff": "@dx_tools//:ruff",
}

def _ignored(tool, class_id, name, binary, forms, capability = "lint", **extra):
    return struct(tool = tool, class_id = class_id, name = name, binary = binary, forms = forms, capability = capability, extra = extra)

def _form(text, ignore, separator = " ", closer = ""):
    return struct(text = text, plain = "", bare = ignore + closer, reasoned = ignore + separator + _REASON.strip() + closer)

def _line_above(text, line, ignore):
    return struct(text = text, plain = line, bare = line + ignore, reasoned = "    #" + _REASON + "\n" + line + ignore)

def _above(text, ignore, comment = "# %s"):
    return struct(text = text, plain = "", bare = ignore, reasoned = (comment % _REASON.strip()) + "\n" + ignore)

_ELIXIR = "defmodule Matrix do\n  @moduledoc false\n\n  @@\n  def show(value), do: IO.inspect(value)\nend\n"

_ERLANG = "-module(a).\n@@\n-export([show/1]).\n\nshow(X) -> erlang:display(X).\n"

_HASKELL = "module A where\n\n@@\nshout :: [String] -> String\nshout names = concat (map reverse names)\n"

_KOTLIN = "package matrix\n\n@@\nfun scaled(value: Int): Int = value * 42\n"

_QML = "import QtQuick\n\nItem {\n@@\n    property string greet: foo\n}\n"

_REGO = "package matrix\n\n@@\n# TODO: write the rule\nallow := true\n"

_GRAPHQL = "query User {\n  user(id: \"1\") {\n    id\n%s  }\n}\n"

_GRAPHQL_RULE = "@graphql-eslint/fields-on-correct-type"

_LUA = "@@\nlocal unused = 1\n"

_PHP = "<?php\n\ndeclare(strict_types=1);\n\nnamespace Dx\\Math;\n\n%s\n{\n    return $a;\n}\n"

_PHP_FUNCTION = "function add(int $a, int $b): int"

_PHP_RULE = "Generic.CodeAnalysis.UnusedFunctionParameter"

_SWIFT = "func tuned(_ pitch: Int) -> Bool {\n%s}\n"

_TERRAFORM = "terraform {\n  required_version = \">= 1.5\"\n}\n\nvariable \"unused\" {%s\n  description = \"Unused.\"\n  type        = string\n}\n"

_TERRAFORM_RULES = "terraform_unused_declarations, terraform_standard_module_structure"

_WORKFLOW = "name: ci\non: issues\npermissions: {}\nconcurrency:\n  group: ci\n  cancel-in-progress: true\njobs:\n  a:\n    name: a\n    runs-on: ubuntu-24.04\n    steps:\n      - run: echo ${{ github.event.issue.title }}@@\n"

_PKL_LSP_PATH_TOOLS = {
    "java": "//java/private/quality/tools:pkl_lsp_java",
    "pkl-lsp-natives.jar": "//java/private/quality/tools:pkl_lsp_natives",
    "pkl-lsp.jar": "//java/private/quality/tools:pkl_lsp_jar",
}

_IGNORED = [
    _ignored("ansible_lint", "ansible", "playbooks/site.yml", "//core/quality/tools/python:ansible_lint", [
        _line_above("---\n- name: Matrix play\n  hosts: all\n  tasks:\n@@\n      ansible.builtin.debug:\n        msg: ready\n", "    - name: lower case", " # noqa: name[casing]"),
    ], config = "//core/quality/configs/ansible_lint:config.yaml"),
    _ignored("bicep", "bicep", "main.bicep", "@dx_tools//:bicep", [
        _form("@@\nparam unused string\n", "#disable-next-line no-unused-params", " // "),
        _form("@@\nparam unused string\n", "#disable-diagnostics no-unused-params", " // "),
    ], config = ":bicep_cfg/bicepconfig.json"),
    _ignored("buildifier", "starlark", "a.bzl", "@dx_tools//:buildifier", [
        struct(text = "\"\"\"Matrix fixture.\"\"\"\n\n@@\nprint(\"a\")\n", plain = "", bare = "# buildifier: disable=print", reasoned = "#" + _REASON + " buildifier: disable=print"),
    ]),
    _ignored("chktex", "latex", "a.tex", "@dx_tools//:chktex", [
        _form("a -- b @@\n", "% chktex 8"),
        _form("@@\na -- b\n", "% chktex-file 8"),
    ]),
    _ignored("cmakelint", "cmake", "CMakeLists.txt", "//core/quality/tools/python:cmakelint", [
        _above("@@\ncmake_minimum_required(VERSION 3.20)\nSET(A b)\n", "# lint_cmake: -readability/mixedcase"),
    ]),
    _ignored("credo", "elixir", "a.ex", "//elixir/private/tools:credo", [
        _above(_ELIXIR, "# credo:disable-for-next-line Credo.Check.Warning.IoInspect"),
        _above(_ELIXIR, "# credo:disable-for-this-file Credo.Check.Warning.IoInspect"),
    ], config = "//core/quality/configs/credo:config.exs"),
    _ignored("deadnix", "nix", "a.nix", "//rust/private/quality/tools:deadnix", [
        _form("let\n  a = 1;\n  @@\n  b = 2;\nin\na\n", "# deadnix: skip"),
    ]),
    _ignored("djlint", "html_template", "a.html", "//core/quality/tools/python:djlint", [
        _form("@@\n<div>\n<img src=\"x\">\n</div>\n", "{# djlint:off H013", closer = " #}"),
        _form("@@\n<div>\n<img src=\"x\">\n</div>\n", "<!-- DJLINT:OFF H013", closer = " -->"),
    ]),
    _ignored("detekt", "kotlin", "Scaled.kt", "//java/private/quality/tools:detekt", [
        _above(_KOTLIN, "@Suppress(\"MagicNumber\")", "// %s"),
        _form(_KOTLIN, "@Suppress(\"detekt:MagicNumber\")", " // "),
        _above("@@\n" + _KOTLIN.replace("@@\n", ""), "@file:Suppress(\"MagicNumber\")", "// %s"),
    ], config = "//core/quality/configs/detekt:config.yml"),
    _ignored("dscanner", "d", "a.d", "@dx_d_dscanner//:dscanner", [
        _form("@@\nmodule a;\n\nprivate void Bad_name() {}\n", "@(\"nolint(dscanner.style.phobos_naming_convention)", "\", \"", "\")"),
        _form("@@\nmodule a;\n\nprivate void Bad_name() {}\n", "@nolint(\"dscanner.style.phobos_naming_convention\")", " // "),
    ], config = "//core/quality/configs/dscanner:config.ini"),
    _ignored("elvis", "erlang", "a.erl", "//erlang/private/tools:elvis", [
        _above(_ERLANG, "-elvis([{elvis_style, no_debug_call, disable}]).", "%% %s"),
        _form(_ERLANG, "-elvis([{elvis_style, no_debug_call, disable}]).", " % "),
    ], config = "//core/quality/configs/elvis:config.config"),
    _ignored("eslint", "javascript", "a.js", "//javascript/private/quality/bin:eslint", [
        _form("@@\nconst unused = 1;\n", "// eslint-disable-next-line no-unused-vars", " -- "),
        _form("const unused = 1; @@\n", "// eslint-disable-line no-unused-vars", " -- "),
        _form("@@\nconst unused = 1;\n", "/* eslint-disable no-unused-vars", " -- ", " */"),
    ], config = ":eslint_cfg/eslint.config.js"),
    _ignored("fortitude", "fortran", "a.f90", "@dx_tools//:fortitude", [
        _form("@@\nprogram p\n  integer :: i\nend program p\n", "! allow(C001)"),
    ]),
    _ignored("graphql_eslint", "graphql", "a.graphql", "//javascript/private/quality/bin:graphql_eslint", [
        _form(_GRAPHQL % "    @@\n    email\n", "# eslint-disable-next-line " + _GRAPHQL_RULE, " -- "),
        _form(_GRAPHQL % "    email @@\n", "# eslint-disable-line " + _GRAPHQL_RULE, " -- "),
        _form("@@\n" + _GRAPHQL % "    email\n", "# eslint-disable " + _GRAPHQL_RULE, " -- "),
    ], config = ":graphql_cfg/graphql.json", toolfile_tools = ["graphql_eslint", "graphql_eslint"], toolfile_srcs = [":graphql_cfg/graphql.json", ":graphql_cfg/schema.graphql"]),
    _ignored("hlint", "haskell", "A.hs", "//haskell/private/tools/hlint/bin", [
        _above(_HASKELL, "{- HLINT ignore \"Use concatMap\" -}", "-- %s"),
        _above(_HASKELL, "{-# ANN module \"HLint: ignore Use concatMap\" #-}", "-- %s"),
        _form(_HASKELL, "{- HLINT ignore \"Use concatMap\" -}", " -- "),
    ], config = "//core/quality/configs/hlint:config.yaml"),
    _ignored("luals", "lua", "a.lua", "//lua/private/tools:luals", [
        _form(_LUA, "---@diagnostic disable-next-line: unused-local"),
        _form("local unused = 1 @@\n", "---@diagnostic disable-line: unused-local"),
        _form(_LUA, "---@diagnostic disable: unused-local"),
        _form(_LUA, "--[[@diagnostic disable: unused-local", closer = " ]]"),
    ], capability = "typecheck", config = "//core/quality/configs/luals:config.json"),
    _ignored("phpcs", "php", "a.php", "//php/private/tools:phpcs", [
        _form(_PHP % (_PHP_FUNCTION + " @@"), "// phpcs:ignore " + _PHP_RULE, " -- "),
        _form(_PHP % ("@@\n" + _PHP_FUNCTION), "// phpcs:disable " + _PHP_RULE, " -- "),
        _form(_PHP % ("@@\n" + _PHP_FUNCTION), "// phpcs:ignoreFile", " -- "),
    ]),
    _ignored("pkl_lsp", "pkl", "a.pkl", "//java/private/quality/tools:pkl_lsp", [
        _form("wide: Number = 1\n\n@@\nnarrow: Int = wide\n", "// noinspection TypeMismatch"),
        _form("wide: Number = 1\n\n@@\nnarrow: Int = wide\n", "// see noinspection TypeMismatch"),
    ], path_tool_owners = ["pkl_lsp"] * len(_PKL_LSP_PATH_TOOLS), path_tool_names = _PKL_LSP_PATH_TOOLS.keys(), path_tool_binaries = _PKL_LSP_PATH_TOOLS.values()),
    _ignored("pmd", "java", "A.java", "//java/private/quality/tools:pmd", [
        _form("import java.util.ArrayList; @@\n\nclass A {}\n", "// NOPMD", " - "),
        _above("import java.util.ArrayList;\n\n@@\nclass A {}\n", "@SuppressWarnings(\"PMD.UnnecessaryImport\")", "// %s"),
    ], config = ":pmd_cfg/pmd.xml"),
    _ignored("qmllint", "qml", "A.qml", "@dx_qt//:qmllint", [
        _above(_QML, "    // qmllint disable unqualified", "    // %s"),
    ]),
    _ignored("regal", "rego", "a.rego", "@dx_tools//:regal", [
        _above(_REGO, "# regal ignore:todo-comment"),
    ], config = "//core/quality/configs/regal:config.yaml"),
    _ignored("selene", "lua", "a.lua", "//rust/private/quality/tools:selene_tool", [
        _form(_LUA, "-- selene: allow(unused_variable)"),
        _form(_LUA, "--# selene: allow(unused_variable)"),
    ]),
    _ignored("shellcheck", "shell", "a.sh", "@dx_tools//:shellcheck", [
        _form("#!/usr/bin/env bash\necho start\n@@\necho $1\n", "# shellcheck disable=SC2086", " # "),
    ]),
    _ignored("swift_lint", "swift", "a.swift", "//swift/private/tools:swift_format", [
        _above("@@\nfunc sum(_ xs: [Int]) -> Int { return xs.first! }\n", "// swift-format-ignore: NeverForceUnwrap", "// %s"),
        _above("@@\n\nfunc sum(_ xs: [Int]) -> Int { return xs.first! }\n", "// swift-format-ignore-file: NeverForceUnwrap", "// %s"),
    ], config = "//core/quality/configs/swift_lint:config.json"),
    _ignored("swiftlint", "swift", "a.swift", "@dx_tools//:swiftlint", [
        _form(_SWIFT % "  @@\n  return pitch == pitch\n", "// swiftlint:disable:next identical_operands", " - "),
        _form(_SWIFT % "  return pitch == pitch @@\n", "// swiftlint:disable:this identical_operands", " - "),
        _form(_SWIFT % "  return pitch == pitch\n  @@\n", "// swiftlint:disable:previous identical_operands", " - "),
        _form(_SWIFT % "  @@\n  return pitch == pitch\n  // swiftlint:enable identical_operands\n", "// swiftlint:disable identical_operands", " - "),
        _form(_SWIFT % "  @@\n  return pitch == pitch\n", "// swiftlint:disable identical_operands", " - "),
    ], config = "//core/quality/configs/swiftlint:config.yml"),
    _ignored("tflint", "terraform", "main.tf", "@dx_tools//:tflint", [
        _form(_TERRAFORM % " @@", "# tflint-ignore: " + _TERRAFORM_RULES, " # "),
        _form("@@\n" + _TERRAFORM % "", "# tflint-ignore-file: " + _TERRAFORM_RULES, " # "),
    ], tool_env = ["tflint=CHECKPOINT_DISABLE=1"]),
    _ignored("tombi", "toml", "a.toml", "@dx_tools//:tombi", [
        _form("@@\n\"\" = 1\n", "# tombi: lint.rules.key-empty.disabled = true", " # "),
        _form("@@\n\n\"\" = 1\n", "#:tombi lint.disabled = true", " # "),
    ]),
    _ignored("trivy_config", "dockerfile", "Dockerfile", "@dx_tools//:trivy", [
        _form("@@\nFROM alpine:latest\nUSER 1000\nHEALTHCHECK NONE\n", "# trivy:ignore:DS-0001"),
        _form("@@\nFROM alpine:latest\nUSER 1000\nHEALTHCHECK NONE\n", "# tfsec:ignore:DS-0001"),
    ]),
    _ignored("yamllint", "yaml", "a.yaml", "//core/quality/tools/python:yamllint", [
        _above("---\n@@\na: yes\n", "# yamllint disable-line rule:truthy"),
        _above("---\n@@\na: yes\n", "# yamllint disable rule:truthy"),
    ], config = "//core/quality/configs/yamllint:config.yaml"),
    _ignored("zizmor", "github_workflow", "ci.yml", "@dx_tools//:zizmor", [
        _form(_WORKFLOW, " # zizmor: ignore[template-injection]"),
    ]),
]

def _variants(entry, names):
    return {
        "matrix/ignores/%s/%s_%s/%s" % (entry.tool, name, index, entry.name): form.text.replace("@@", {"plain": form.plain, "reasoned": form.reasoned, "reasonless": form.bare}[name])
        for index, form in enumerate(entry.forms)
        for name in names
    }

def _tool_case(entry):
    return matrix_case(
        name = "matrix_%s_ignores" % entry.tool,
        capability = entry.capability,
        tool = entry.tool,
        source_class = entry.class_id,
        binary = entry.binary,
        generated = _variants(entry, ["plain", "reasoned", "reasonless"]),
        platforms = ["linux_x86_64"],
        **entry.extra,
    )

def _guard_case(name, variant):
    generated = {}
    for entry in _IGNORED:
        generated.update(_variants(entry, [variant]))
    return matrix_case(
        name = name,
        capability = "lint",
        tool = "ast_grep",
        source_class = ",".join(sorted({entry.class_id: True for entry in _IGNORED})),
        binary = _LINTERS["ast_grep"],
        generated = generated,
    )

_IGNORED_SOURCES = {
    "//core/quality/testdata/clang_syntax:ignored.c": "c",
    "//core/quality/testdata/clang_syntax:tidy_ignored.c": "c",
    "//core/quality/testdata/dialyzer:lib/dx_elixir_ignored.ex": "elixir",
    "//core/quality/testdata/dialyzer:src/dx_dialyzer_ignored.erl": "erlang",
    "//core/quality/testdata/dotnet_owned:Ignored.cs": "csharp",
    "//core/quality/testdata/dotnet_owned:TypecheckIgnored.cs": "csharp",
    "//core/quality/testdata/elixirc:lib/dx_elixirc_ignored.ex": "elixir",
    "//core/quality/testdata/erlc:src/dx_erlc_ignored.erl": "erlang",
    "//core/quality/testdata/fsharp_owned:Ignored.fs": "fsharp",
    "//core/quality/testdata/fsharp_owned:LintIgnored.fs": "fsharp",
    "//core/quality/testdata/haskell_owned:Ignored.hs": "haskell",
    "//core/quality/testdata/jvm_owned:JavaIgnored.java": "java",
    "//core/quality/testdata/jvm_owned:KotlinIgnored.kt": "kotlin",
    "//core/quality/testdata/jvm_owned:ScalaIgnored.scala": "scala",
    "//core/quality/testdata/nvcc_syntax:ignored.cu": "cuda",
    "//core/quality/testdata/ocaml_owned:ignored.ml": "ocaml",
    "//core/quality/testdata/profiles/scala:Ignored.scala": "scala",
    "//core/quality/testdata:spotbugs_matrix/SpotbugsIgnored.java": "java",
    "//swift/tests/conformance:IgnoredWarnings.swift": "swift",
}

SUPPRESSION_CASES = [
    matrix_case(
        name = "matrix_python_lint_ignores_with_reasons",
        capability = "lint",
        tool = _LINTERS.keys(),
        source_class = "python",
        binary = _LINTERS.values(),
        generated = _ignores("reasons", _REASON),
    ),
    matrix_case(
        name = "matrix_python_lint_ignores_without_reasons",
        capability = "lint",
        tool = _LINTERS.keys(),
        source_class = "python",
        binary = _LINTERS.values(),
        generated = _ignores("reasonless", "") | _python("reasonless", "blanket", "import os  # noqa\n"),
    ),
    matrix_case(
        name = "matrix_python_lint_ignores_banned",
        capability = "lint",
        tool = "ast_grep",
        source_class = "python",
        binary = _LINTERS["ast_grep"],
        generated = _ignores("banned", _REASON) | _python("banned", "blanket", "import os  # noqa\n") | _python("banned", "ty_blanket", "label: int = \"text\"  # ty: ignore\n"),
        config = "@dx_ast_grep//:ban.yml",
    ),
    matrix_case(
        name = "matrix_python_typecheck_ignores_with_reasons",
        capability = "typecheck",
        tool = "ty",
        source_class = "python",
        binary = "@dx_tools//:ty",
        generated = _type_ignores("ty_reasons", _REASON),
        config = "//core/quality/configs/ty:config.toml",
    ),
    matrix_case(
        name = "matrix_ast_grep_suppressions",
        capability = "lint",
        tool = "ast_grep",
        source_class = "",
        binary = "@dx_tools//:ast_grep",
        generated = {_path(class_id): text for class_id, (_, text) in _SAMPLES.items()},
        stages = ["ast_grep;%s;%s" % (",".join(_SAMPLES.keys()), ",".join(sorted([_path(class_id) for class_id in _SAMPLES])))],
    ),
] + [_tool_case(entry) for entry in _IGNORED] + [
    _guard_case("matrix_ast_grep_ignores_with_reasons", "reasoned"),
    _guard_case("matrix_ast_grep_ignores_without_reasons", "reasonless"),
    matrix_case(
        name = "matrix_spotbugs_ignores",
        capability = "lint",
        tool = "spotbugs",
        binary = "//java/private/quality/tools:spotbugs",
        source_class = "java",
        src = ":spotbugs_matrix/SpotbugsIgnored.java",
        platforms = ["linux_x86_64"],
        toolfile_tools = ["spotbugs"],
        toolfile_srcs = [":spotbugs_ignored"],
        toolfile_rels = ["dx-spotbugs/owned/core/quality/testdata/libspotbugs_ignored.jar"],
    ),
    matrix_case(
        name = "matrix_scalafix_ignores",
        capability = "lint",
        tool = "scalafix",
        binary = "@dx_scala_toolchains//:scalafix_impl",
        source_class = "scala",
        srcs = ["//core/quality/testdata/profiles/scala:Ignored.scala"],
        path = "core/quality/testdata/profiles/scala/Ignored.scala",
        args_tool = "scalafix",
        args_values = ["--scalac-options", "-Wunused"],
        platforms = ["linux_x86_64"],
        toolfile_tools = ["scalafix", "scalafix", "scalafix"],
        toolfile_srcs = ["//core/quality/testdata/profiles/scala:ignored", "@maven//:org_scala_lang_scala_library", "//core/quality/configs/scalafix:config.conf"],
        toolfile_rels = ["dx-scalafix/owned/core/quality/testdata/profiles/scala/libignored.jar", "dx-scalafix/aux/0-scala-library.jar", ""],
        config_tools = ["scalafix"],
        config_files = ["//core/quality/configs/scalafix:config.conf"],
    ),
    matrix_case(
        name = "matrix_ast_grep_ignores_in_sources",
        capability = "lint",
        tool = "ast_grep",
        source_class = ",".join(sorted({class_id: True for class_id in _IGNORED_SOURCES.values()})),
        binary = _LINTERS["ast_grep"],
        srcs = _IGNORED_SOURCES.keys(),
        path = ",".join(sorted([label.removeprefix("//").replace(":", "/") for label in _IGNORED_SOURCES])),
    ),
]
