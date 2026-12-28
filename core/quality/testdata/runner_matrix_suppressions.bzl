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
        config = "//core/quality/configs/ast_grep:ban.yml",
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
]
