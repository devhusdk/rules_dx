"""Schema tests for the support matrix facts."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//cc/private/toolchain:pins.bzl", "GCC_VERSION", "LLVM_CLANG_VERSION", "MSVC_CL_BUILD")
load("//core/pins:dx_doxygen.bzl", DOXYGEN = "DATA")
load("//core/platforms:limits.bzl", "LIMITS")
load("//core/testing:defs.bzl", "expect_equal", "expect_true", "starlark_test")
load("//tools/docs/avro:defs.bzl", "avro_docs")
load("//tools/docs/cc:defs.bzl", "cc_docs", "cuda_docs")
load("//tools/docs/components:defs.bzl", "astro_docs", "mdx_docs", "svelte_docs", "vue_docs")
load("//tools/docs/d:defs.bzl", "d_docs")
load("//tools/docs/dart:defs.bzl", "dart_docs")
load("//tools/docs/dotnet:defs.bzl", "csharp_docs", "fsharp_docs")
load("//tools/docs/elixir:defs.bzl", "elixir_docs")
load("//tools/docs/erlang:defs.bzl", "erlang_docs")
load("//tools/docs/fortran:defs.bzl", "fortran_docs")
load("//tools/docs/go:defs.bzl", "go_docs")
load("//tools/docs/haskell:defs.bzl", "haskell_docs")
load("//tools/docs/javascript:defs.bzl", "javascript_docs")
load("//tools/docs/julia:defs.bzl", "julia_docs")
load("//tools/docs/jvm:defs.bzl", "java_docs", "kotlin_docs", "scala_docs")
load("//tools/docs/lua:defs.bzl", "lua_docs")
load("//tools/docs/ocaml:defs.bzl", "ocaml_docs")
load("//tools/docs/perl:defs.bzl", "perl_docs")
load("//tools/docs/php:defs.bzl", "php_docs")
load("//tools/docs/powershell:defs.bzl", "powershell_docs")
load("//tools/docs/protobuf:defs.bzl", "protobuf_docs")
load("//tools/docs/python:defs.bzl", "python_docs")
load("//tools/docs/ruby:defs.bzl", "ruby_docs")
load("//tools/docs/rust:library.bzl", "rust_docs")
load("//tools/docs/swift:defs.bzl", "swift_docs")
load("//tools/docs/typescript:defs.bzl", "typescript_docs")
load("//tools/docs/zig:defs.bzl", "zig_docs")
load(":facts.bzl", "column_problems", "support_matrix_facts_dict", "tool_not_applicable")
load(":languages.bzl", "BENCH", "DEPENDENCIES", "DOC_TOOLS", "FUZZ", "PLATFORMS", "unmanaged_deps")

visibility("private")

_SHARD_RULES = {
    "avro_docs": avro_docs,
    "astro_docs": astro_docs,
    "cc_docs": cc_docs,
    "csharp_docs": csharp_docs,
    "dart_docs": dart_docs,
    "d_docs": d_docs,
    "cuda_docs": cuda_docs,
    "fortran_docs": fortran_docs,
    "elixir_docs": elixir_docs,
    "erlang_docs": erlang_docs,
    "fsharp_docs": fsharp_docs,
    "go_docs": go_docs,
    "haskell_docs": haskell_docs,
    "java_docs": java_docs,
    "julia_docs": julia_docs,
    "javascript_docs": javascript_docs,
    "kotlin_docs": kotlin_docs,
    "lua_docs": lua_docs,
    "mdx_docs": mdx_docs,
    "ocaml_docs": ocaml_docs,
    "perl_docs": perl_docs,
    "php_docs": php_docs,
    "powershell_docs": powershell_docs,
    "protobuf_docs": protobuf_docs,
    "python_docs": python_docs,
    "ruby_docs": ruby_docs,
    "rust_docs": rust_docs,
    "scala_docs": scala_docs,
    "svelte_docs": svelte_docs,
    "swift_docs": swift_docs,
    "typescript_docs": typescript_docs,
    "vue_docs": vue_docs,
    "zig_docs": zig_docs,
}

def _doc_problems(facts):
    problems = []
    for row in facts["rows"]:
        if row["section"] == "languages" and row["name"] not in DOC_TOOLS:
            problems.append("missing " + row["name"])
    row_names = [row["name"] for row in facts["rows"]]
    for name, entry in DOC_TOOLS.items():
        if name not in row_names:
            problems.append("unknown row " + name)
        elif entry and entry["shard"] not in _SHARD_RULES:
            problems.append(name + " names missing shard " + entry["shard"])
    for row in facts["rows"]:
        if row["name"] in DOC_TOOLS:
            entry = DOC_TOOLS[row["name"]]
            want = entry["shard"] if entry else ""
            if row.get("docs_rule") != want:
                problems.append(row["name"] + " docs_rule " + repr(row.get("docs_rule")) + " is not " + repr(want))
    return problems

def _dependency_problems(facts):
    languages = [row["name"] for row in facts["rows"] if row["section"] == "languages"]
    problems = ["missing " + name for name in languages if name not in DEPENDENCIES]
    return problems + ["unknown row " + name for name in DEPENDENCIES if name not in languages]

def _macro_problems(facts, macros, suffix):
    languages = [row["name"] for row in facts["rows"] if row["section"] == "languages"]
    return [
        "bad macro " + name + ":" + macro
        for name, macro in macros.items()
        if name not in languages or macro != name + suffix
    ]

def _families_resolve(facts):
    return [
        row["name"] + ":" + family
        for row in facts["rows"]
        for family in row["families"]
        if family not in facts["quality"]
    ]

def _not_applicable_problems(facts):
    return [
        capability + ":" + family
        for capability, entries in facts["not_applicable"].items()
        for family in entries
        if family not in facts["quality"] or facts["quality"][family].get(capability, []) != []
    ]

def _typecheck_gaps(facts):
    declared = facts["not_applicable"]["typecheck"]
    gaps = []
    for row in facts["rows"]:
        if row["section"] == "compilers" or (row["section"] == "targets" and not row["families"]):
            continue
        tools = [tool for family in row["families"] for tool in facts["quality"][family]["typecheck"]]
        not_applicable = bool(row["families"]) and all([family in declared for family in row["families"]])
        if not tools and not not_applicable:
            gaps.append(row["name"])
    return gaps

def support_matrix_facts_tests(name):
    """Declares the support matrix facts schema test."""
    facts = support_matrix_facts_dict()
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "platform order is fixed",
                [platform["id"] for platform in facts["platforms"]],
                [platform["id"] for platform in PLATFORMS],
            ),
            expect_equal("every language has a doc tool or a gap", _doc_problems(facts), []),
            expect_equal("every language shows its dependency sets or none", _dependency_problems(facts), []),
            expect_equal(
                "every language with unmanaged lock files has a row that names them",
                [name for name, lang in LANGS.items() if "unmanaged_lockfiles" in lang and name not in DEPENDENCIES],
                [],
            ),
            expect_equal(
                "unmanaged lock files follow the sets, then their reason",
                [
                    unmanaged_deps(None, "`uv`", "r"),
                    unmanaged_deps({"a": "x"}, None, None),
                    unmanaged_deps({"a": "x", "b": "x"}, "`uv`", "r"),
                ],
                ["`uv`", "none for `a`", "`uv`; none for `a` and `b`: r"],
            ),
            expect_equal(
                "every language has a page",
                [row["name"] for row in facts["rows"] if row["section"] == "languages" and not row["page"]],
                [],
            ),
            expect_equal("every family resolves", _families_resolve(facts), []),
            expect_equal(
                "Doxygen docs are limited to the platforms with a pinned build",
                LIMITS["cc_doxygen"]["platforms"],
                sorted([platform["id"] for platform in PLATFORMS if platform["id"] in DOXYGEN["cells"]]),
            ),
            expect_equal(
                "rows are sorted by name",
                [row["name"] for row in facts["rows"]],
                sorted([row["name"] for row in facts["rows"]]),
            ),
            expect_equal("not applicable families have no tools", _not_applicable_problems(facts), []),
            expect_equal(
                "typecheck no rows are an explicit snapshot",
                _typecheck_gaps(facts),
                [],
            ),
            expect_equal(
                "records merge per family, capability and tool",
                tool_not_applicable([
                    {"family": "f", "capability": "lint", "tool": "a", "unsupported": {"windows_arm64": "x"}},
                    {"family": "f", "capability": "lint", "tool": "a", "unsupported": {"windows_arm64": "x", "windows_x86_64": "y"}},
                    {"family": "f", "capability": "lint", "tool": "b"},
                    {"family": "g", "capability": "typecheck", "tool": "a", "unsupported": {"windows_arm64": "z"}},
                ]),
                {
                    "f": {"lint": {"a": {"windows_arm64": "x", "windows_x86_64": "y"}}},
                    "g": {"typecheck": {"a": {"windows_arm64": "z"}}},
                },
            ),
            expect_equal(
                "a column needs a value or a reason, and a tool that runs",
                column_problems(
                    [
                        {"name": "a", "section": "languages"},
                        {"name": "b", "section": "languages"},
                        {"families": ["a"], "name": "c", "section": "formats"},
                        {"name": "d", "section": "formats"},
                        {"families": ["a"], "name": "e", "section": "targets"},
                        {"families": [], "name": "f", "section": "targets"},
                    ],
                    {
                        "a": {"lint": ["linter"], "typecheck": ["compiler"]},
                        "b": {"lint": [], "typecheck": []},
                    },
                    {
                        "bench": {"a": "a_bench"},
                        "dead_code": {
                            "a": {"compiler": ["unused"], "linter": ["unused"]},
                            "b": {"linter": ["unused"]},
                            "c": {"linter": []},
                        },
                        "fuzz": {},
                    },
                    {
                        "a": {"fuzz": {"reason": "no fuzzer"}},
                        "b": {"bench": {"reason": ""}},
                        "d": {"dead_code": {"reason": "prose"}},
                    },
                ),
                [
                    "b needs a bench value or gap(reason)",
                    "b needs a fuzz value or gap(reason)",
                    "b names linter for dead_code, which does not run for it",
                    "c names no dead_code rule of linter",
                    "e needs a dead_code value or gap(reason)",
                ],
            ),
            expect_equal(
                "compiler rows have no families",
                [row["name"] for row in facts["rows"] if row["section"] == "compilers" and row["families"]],
                [],
            ),
            expect_equal(
                "compiler rows include cc_llvm, cc_gcc and cc_msvc",
                [row["name"] for row in facts["rows"] if row["section"] == "compilers"],
                ["cc_gcc", "cc_llvm", "cc_msvc"],
            ),
            expect_equal(
                "compiler identity",
                {row["name"]: row["identity"] for row in facts["rows"] if row["section"] == "compilers"},
                {
                    "cc_gcc": {"compiler": "gcc", "coverage": "gcov", "driver": "gnu", "platform_probes": {"linux_arm64": "//cc/tests:identity_gcc_arm64_native"}, "probe": "//cc/tests:identity_gcc", "version": GCC_VERSION},
                    "cc_llvm": {"compiler": "llvm", "coverage": "llvm", "driver": "gnu", "platform_probes": {}, "probe": "//cc/tests:identity", "version": LLVM_CLANG_VERSION},
                    "cc_msvc": {"compiler": "msvc", "coverage": "", "driver": "msvc", "platform_probes": {"windows_arm64": "//cc/tests:identity_msvc_arm64_native"}, "probe": "//cc/tests:identity_msvc", "version": MSVC_CL_BUILD},
                },
            ),
            expect_equal(
                "api compat tools name a publishing rule each",
                [rule for rule, tool in facts["api_compat_tools"].items() if not rule.endswith("_deploy") or not tool],
                [],
            ),
            expect_equal("bench macros name a language row each", _macro_problems(facts, BENCH, "_bench"), []),
            expect_equal("fuzz macros name a language row each", _macro_problems(facts, FUZZ, "_fuzz_test"), []),
            expect_true("rows are listed", len(facts["rows"]) > 0),
        ],
    )
