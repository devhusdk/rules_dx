"""Unit tests for real-adapter pipeline construction."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_analysistest", "platform_target_test")
load("//core/quality/testdata:all_languages.bzl", "merge_inherited_sources", "real_haskell_lint_aspect", "real_ocaml_lint_aspect", "real_policy_error", "real_rust_typecheck_aspect", "real_skip_notes", "real_tool_table_error", "real_tool_table_shape_error", "real_typecheck_aspect", "real_unavailable_tools")
load("//core/quality/testdata:platform_subject.bzl", "platform_subject_rule")
load("//core/testing:config_subject.bzl", "config_subject_rule")
load("//core/testing:defs.bzl", "coverage_subject_settings", "expect_equal", "starlark_test", "target_test")
load("//go/private:go_analysis.bzl", "go_lang_version", "go_lint_version")
load("//rust/private/quality:rust.bzl", RUST_TOOLCHAIN = "TOOLCHAIN")
load("//rust/private/quality:rust_clippy.bzl", "DxClippyInfo")
load("//sql/private:providers.bzl", "sql_dialect_error")
load(":adapters.bzl", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY", "check_only_classes")
load(":families/core.bzl", _CORE_SHARD_SPECS = "SHARD_SPECS", _CORE_TOOLS = "TOOLS")
load(":pipeline.bzl", "check_only_sources", "filter_pipeline_by_tools", "ordered_pipeline_paths", "pipeline_stages", "prune_tool_generated_sources", "real_request_doc", "real_request_mapping", "real_request_stage", "real_request_tool", "real_request_tool_env", "real_request_tool_file", "resolve_pipeline")
load(":policy.bzl", "family_section_error")
load(":quality_tool.bzl", "DxQualityToolInfo")
load(":real_core.bzl", "real_config", "real_in_main_repo", "real_merged_output_groups", "real_target_tool")
load(":unavailable_tool.bzl", "DxUnavailableToolInfo")

visibility(["//core/quality/testdata", "//core/quality/tests/all_languages"])

def _f(path, is_source = True, extension = "rs", repo_name = ""):
    return struct(path = path, is_source = is_source, extension = extension, owner = struct(repo_name = repo_name))

def _merged(direct, inherited):
    out = merge_inherited_sources({k: depset(v) for k, v in direct.items()}, inherited, "rust")
    return {k: [f.path for f in v.to_list()] for k, v in out.items()}

_LINT_SELECTIONS = {
    "go": ["errcheck", "govet"],
    "javascript": ["biome"],
    "json": ["biome"],
    "markdown": ["markdown_check", "vale"],
    "rust": ["clippy"],
    "starlark": ["buildifier"],
    "toml": ["taplo"],
    "typescript": ["biome"],
}

_FORMAT_SELECTIONS = {
    "javascript": ["biome"],
    "json": ["prettier"],
    "markdown": [],
    "rust": ["rustfmt"],
    "starlark": ["buildifier"],
    "toml": ["taplo"],
    "typescript": ["biome"],
}

_TYPECHECK_SELECTIONS = {
    "go": ["gotype"],
    "java": ["javac"],
    "javascript": [],
    "json": [],
    "kotlin": ["kotlinc"],
    "markdown": [],
    "rust": ["rustc"],
    "starlark": [],
    "toml": [],
    "tsx": ["tsc"],
    "typescript": ["tsc"],
}

_WIRED_FORMAT_TOOLS = [
    "biome",
    "buildifier",
    "google_java_format",
    "ktfmt",
    "prettier",
    "ruff",
    "rustfmt",
    "taplo",
]

_WIRED_TYPECHECK_TOOLS = [
    "rustc",
    "ty",
]

_DIRECT_SOURCES = {
    "javascript": ["src/app.js", "src/view.jsx"],
    "json": ["config/data.json"],
    "markdown": ["doc/guide.md"],
    "rust": ["src/lib.rs", "src/main.rs"],
    "starlark": ["BUILD.bazel"],
    "toml": ["Cargo.toml"],
    "typescript": ["src/main.ts", "src/app.tsx"],
}

_FILE_TOOL = {"capabilities": ["lint"], "kind": "file", "resources": "light", "shard": "core"}

_TOOLCHAIN_TOOL = {"capabilities": ["lint"], "kind": "toolchain", "resources": "heavy", "shard": "rust", "toolchain_file": "clippy_driver"}

_OWNER = real_target_tool("sentinel_rules", "sentinel_defs", "sentinel_tool")

_ENTRY = "a.B.main"

_SETTING_TOOL = {"capabilities": ["format"], "kind": "setting", "resources": "light", "shard": "core"}

def _shape_error(table):
    return real_tool_table_shape_error(table, RUST_TOOLCHAIN.files)

def _merged_groups(groups):
    merged = real_merged_output_groups([{k: depset(v) for k, v in group.items()} for group in groups])
    return {k: v.to_list() for k, v in merged.items()}

_CORE_SHARDS = real_config(_CORE_TOOLS, _CORE_SHARD_SPECS).shards

def _always_on_tool_attrs(names):
    return sorted([attr for shard in ["real_format", "real_lint", "real_typecheck"] for attr in _CORE_SHARDS[shard]["attrs"] if attr in names])

def _core_tool_attrs(shard):
    return sorted([attr for attr in _CORE_SHARDS[shard]["attrs"] if attr.removeprefix("_") in _CORE_TOOLS])

def real_pipeline_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "each core shard carries only the tool attrs of its own capability, so a run fetches no other tool",
                [
                    (shard, attr)
                    for shard in ["real_format", "real_lint", "real_typecheck"]
                    for attr in _core_tool_attrs(shard)
                    if not REAL_ADAPTERS[attr.removeprefix("_")].get(_CORE_SHARDS[shard]["capability"])
                ],
                [],
            ),
            expect_equal(
                "the core shards every scoped check attaches carry no biome, docstrfmt, typos or vale attr",
                _always_on_tool_attrs(["_biome", "_docstrfmt", "_typos", "_vale"]),
                [],
            ),
            expect_equal(
                "each capability of a tool runs in a shard: a spec with that capability or a derived one, which a spec of its name extends",
                {
                    name: (shard["tools"], shard["suffix"], shard.get("requires", []))
                    for name, shard in real_config(
                        {
                            "biome": {"capabilities": ["format", "lint"], "kind": "file", "resources": "light"},
                            "taplo": _FILE_TOOL | {"capabilities": ["format", "lint"], "shard": "toml"},
                        },
                        {
                            "main_lint": {"capability": "lint", "suffix": ""},
                            "real_web_format": {"requires": ["other"]},
                        },
                        shard = "web",
                    ).shards.items()
                },
                {
                    "main_lint": (["biome"], "", []),
                    "real_toml_format": (["taplo"], "-toml", []),
                    "real_toml_lint": (["taplo"], "-toml", []),
                    "real_web_format": (["biome"], "-web", ["other"]),
                },
            ),
            expect_equal(
                "a shard carries the config attr of each tool that reads a native config, its own or its source's",
                [attr for attr in real_config({tool: _FILE_TOOL for tool in ["asciidoctor", "biome", "helm"]}, {"real_lint": {"capability": "lint", "doc": "lint", "shard": "core"}}).shards["real_lint"]["attrs"] if attr.endswith("_config")],
                ["_biome_config", "_helm_config"],
            ),
            expect_equal(
                "quality aspects propagate into main repository targets and stop at external ones",
                [real_in_main_repo(struct(rule = struct(label = Label(label)))) for label in ["//core/quality:real_core", "@bazel_skylib//lib:paths", "@dx_crates//dx_http:data.bzl"]],
                [True, False, False],
            ),
            expect_equal(
                "merged output groups keep the results and skip notes of every target and declare every group",
                [
                    _merged_groups([{"dx_results": ["own.pb"], "dx_results_unsafe": ["own.pb"], "dx_skips": ["own.txt"]}, {"dx_results": ["crate.pb"], "dx_results_unsafe": ["crate-unsafe.pb"]}]),
                    _merged_groups([{"dx_skips": ["own.txt"]}, {"dx_results": ["crate.pb"], "dx_skips": ["crate.txt"]}]),
                    _merged_groups([{"other": ["x"]}]),
                ],
                [
                    {"dx_inputs": [], "dx_link_inputs": [], "dx_link_requests": [], "dx_results": ["own.pb", "crate.pb"], "dx_results_unsafe": ["own.pb", "crate-unsafe.pb"], "dx_skips": ["own.txt"]},
                    {"dx_inputs": [], "dx_link_inputs": [], "dx_link_requests": [], "dx_results": ["crate.pb"], "dx_results_unsafe": [], "dx_skips": ["own.txt", "crate.txt"]},
                    {"dx_inputs": [], "dx_link_inputs": [], "dx_link_requests": [], "dx_results": [], "dx_results_unsafe": [], "dx_skips": []},
                ],
            ),
            expect_equal(
                "merge_inherited_sources fills an empty dict",
                _merged({}, [_f("a/lib.rs")]),
                {"rust": ["a/lib.rs"]},
            ),
            expect_equal(
                "merge_inherited_sources keeps own files first and dedupes",
                _merged({"rust": [_f("a/t.rs")]}, [_f("a/lib.rs"), _f("a/t.rs")]),
                {"rust": ["a/t.rs", "a/lib.rs"]},
            ),
            expect_equal(
                "merge_inherited_sources drops generated, non-rs and external files",
                _merged({}, [_f("o/g.rs", is_source = False), _f("a/x.c", extension = "c"), _f("e/l.rs", repo_name = "ext")]),
                {},
            ),
            expect_equal(
                "pipeline_stages gives a jupyter-only target no stage under a python-only policy",
                pipeline_stages(
                    ["jupyter"],
                    "lint",
                    {"python": ["ruff"]},
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [],
            ),
            expect_equal(
                "a jupyter linter runs only when the family selects it",
                [
                    pipeline_stages(
                        ["jupyter"],
                        "lint",
                        {"jupyter": ["ruff"]},
                        REAL_CLASS_TO_FAMILY,
                        REAL_ADAPTERS,
                    ),
                    pipeline_stages(
                        ["jupyter"],
                        "lint",
                        {"jupyter": ["notebook_outputs"]},
                        REAL_CLASS_TO_FAMILY,
                        REAL_ADAPTERS,
                    ),
                ],
                [
                    [{"classes": ["jupyter"], "tool": "ruff"}],
                    [{"classes": ["jupyter"], "tool": "notebook_outputs"}],
                ],
            ),
            expect_equal(
                "real_policy_error passes a policy whose families each disable or select, and reports the first bad family by name whatever the dict order",
                [
                    real_policy_error(struct(families = {"b": struct(lint = [], disabled = ["lint"]), "a": struct(lint = [], disabled = ["lint"])}), "lint", "t"),
                    real_policy_error(struct(families = {"c": struct(lint = [], disabled = ["lint"]), "b": struct(lint = [], disabled = []), "a": struct(lint = [], disabled = [])}), "lint", "t"),
                    real_policy_error(struct(families = {"a": struct(lint = [], disabled = []), "b": struct(lint = [], disabled = []), "c": struct(lint = [], disabled = ["lint"])}), "lint", "t"),
                ],
                [
                    "",
                    "t: policy: family 'a' leaves capability 'lint' unconfigured; select tools or disable 'lint'",
                    "t: policy: family 'a' leaves capability 'lint' unconfigured; select tools or disable 'lint'",
                ],
            ),
            expect_equal(
                "pipeline_stages builds format stages in tool order",
                pipeline_stages(
                    ["toml", "starlark", "rust"],
                    "format",
                    _FORMAT_SELECTIONS,
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [
                    {"classes": ["starlark"], "tool": "buildifier"},
                    {"classes": ["rust"], "tool": "rustfmt"},
                    {"classes": ["toml"], "tool": "taplo"},
                ],
            ),
            expect_equal(
                "pipeline_stages orders python linters in registry order",
                pipeline_stages(
                    ["python"],
                    "lint",
                    {"python": ["ruff", "pydoclint"]},
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [
                    {"classes": ["python"], "tool": "pydoclint"},
                    {"classes": ["python"], "tool": "ruff"},
                ],
            ),
            expect_equal(
                "pipeline_stages orders the javascript linters in registry order",
                pipeline_stages(
                    ["javascript"],
                    "lint",
                    {"javascript": ["eslint", "biome"]},
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [
                    {"classes": ["javascript"], "tool": "biome"},
                    {"classes": ["javascript"], "tool": "eslint"},
                ],
            ),
            expect_equal(
                "pipeline_stages builds one tsc typecheck stage",
                pipeline_stages(
                    ["typescript", "tsx"],
                    "typecheck",
                    _TYPECHECK_SELECTIONS,
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [{"classes": ["tsx", "typescript"], "tool": "tsc"}],
            ),
            expect_equal(
                "pipeline_stages keeps eslint for typescript",
                pipeline_stages(
                    ["typescript"],
                    "lint",
                    {"typescript": ["eslint"]},
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [{"classes": ["typescript"], "tool": "eslint"}],
            ),
            expect_equal(
                "pipeline_stages omits typecheck with no rust sources",
                pipeline_stages(
                    ["toml", "starlark"],
                    "typecheck",
                    _TYPECHECK_SELECTIONS,
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [],
            ),
            expect_equal(
                "pipeline_stages omits classes no real adapter supports",
                pipeline_stages(
                    ["python"],
                    "lint",
                    _LINT_SELECTIONS,
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [],
            ),
            expect_equal(
                "pipeline_stages omits markdown format (markdown lint tools are lint-only)",
                pipeline_stages(
                    ["markdown"],
                    "format",
                    _FORMAT_SELECTIONS,
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [],
            ),
            expect_equal(
                "resolve_pipeline builds one lint stage per tool in tool order with its exact sources",
                resolve_pipeline(
                    ["toml", "rust", "markdown", "starlark"],
                    _DIRECT_SOURCES,
                    "lint",
                    _LINT_SELECTIONS,
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [
                    {
                        "classes": ["starlark"],
                        "sources": ["BUILD.bazel"],
                        "tool": "buildifier",
                    },
                    {
                        "classes": ["rust"],
                        "sources": ["src/lib.rs", "src/main.rs"],
                        "tool": "clippy",
                    },
                    {
                        "classes": ["markdown"],
                        "sources": ["doc/guide.md"],
                        "tool": "markdown_check",
                    },
                    {
                        "classes": ["toml"],
                        "sources": ["Cargo.toml"],
                        "tool": "taplo",
                    },
                    {
                        "classes": ["markdown"],
                        "sources": ["doc/guide.md"],
                        "tool": "vale",
                    },
                ],
            ),
            expect_equal(
                "resolve_pipeline omits real stages with no files present",
                resolve_pipeline(
                    ["toml", "starlark", "rust"],
                    {"rust": ["src/lib.rs"]},
                    "format",
                    _FORMAT_SELECTIONS,
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [
                    {
                        "classes": ["rust"],
                        "sources": ["src/lib.rs"],
                        "tool": "rustfmt",
                    },
                ],
            ),
            expect_equal(
                "resolve_pipeline carries the exact javascript, json, and typescript lint subset",
                resolve_pipeline(
                    ["javascript", "json", "typescript"],
                    _DIRECT_SOURCES,
                    "lint",
                    _LINT_SELECTIONS,
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [
                    {
                        "classes": ["javascript", "json", "typescript"],
                        "sources": ["config/data.json", "src/app.js", "src/app.tsx", "src/main.ts", "src/view.jsx"],
                        "tool": "biome",
                    },
                ],
            ),
            expect_equal(
                "resolve_pipeline carries the exact typecheck source subset",
                resolve_pipeline(
                    ["toml", "starlark", "rust"],
                    _DIRECT_SOURCES,
                    "typecheck",
                    _TYPECHECK_SELECTIONS,
                    REAL_CLASS_TO_FAMILY,
                    REAL_ADAPTERS,
                ),
                [
                    {
                        "classes": ["rust"],
                        "sources": ["src/lib.rs", "src/main.rs"],
                        "tool": "rustc",
                    },
                ],
            ),
            expect_equal(
                "the real tool table is well formed and every tool capability has a shard",
                real_tool_table_error(),
                "",
            ),
            expect_equal(
                "an optional pin with no file is unavailable, a single file or an override is not",
                real_unavailable_tools(
                    {"hlint": _FILE_TOOL | {"fallback": "x"}, "ormolu": _FILE_TOOL | {"fallback": "x"}, "biome": _FILE_TOOL},
                    ["hlint", "ormolu", "biome", "hlint"],
                    {},
                    {"hlint": 0, "ormolu": 1, "biome": 0},
                ),
                ["hlint"],
            ),
            expect_equal(
                "a delegated optional pin is not unavailable",
                real_unavailable_tools({"hlint": _FILE_TOOL | {"fallback": "x"}}, ["hlint"], {"hlint": True}, {"hlint": 0}),
                [],
            ),
            expect_equal(
                "a marked executable is unavailable unless delegated",
                [
                    real_unavailable_tools({"zanuda": _FILE_TOOL | {"kind": "executable"}}, ["zanuda"], {}, {}, {"zanuda": True}),
                    real_unavailable_tools({"zanuda": _FILE_TOOL | {"kind": "executable"}}, ["zanuda"], {"zanuda": True}, {}, {"zanuda": True}),
                ],
                [["zanuda"], []],
            ),
            expect_equal(
                "a marked target-carried setting tool is unavailable",
                real_unavailable_tools({"swift_lint": _FILE_TOOL | {"kind": "setting", "target_tool": _OWNER}}, ["swift_lint"], {}, {}, {"swift_lint": True}),
                ["swift_lint"],
            ),
            expect_equal(
                "skip notes name the tool and the stub's message or the reason when known",
                real_skip_notes(["hlint", "kubeconform", "zanuda"], {"zanuda": "windows_arm64: no build"}, {"kubeconform": "off here"}),
                [
                    "hlint: skipped, no pinned artifact for this execution platform",
                    "kubeconform: skipped, off here",
                    "zanuda: skipped, no pinned artifact for this execution platform (windows_arm64: no build)",
                ],
            ),
            expect_equal(
                "a well-formed table passes",
                _shape_error({"biome": _FILE_TOOL}),
                "",
            ),
            expect_equal(
                "an unknown kind is rejected",
                _shape_error({"biome": _FILE_TOOL | {"kind": "binary"}}),
                "real aspects: table tool 'biome' names unknown kind 'binary'",
            ),
            expect_equal(
                "a toolchain tool reads no tool flag",
                _shape_error({"clippy": _TOOLCHAIN_TOOL | {"flag": "clippy"}}),
                "real aspects: table tool 'clippy' must not set a flag for kind 'toolchain'",
            ),
            expect_equal(
                "a toolchain tool needs a known toolchain file",
                _shape_error({"clippy": _TOOLCHAIN_TOOL | {"toolchain_file": "cargo"}}),
                "real aspects: table tool 'clippy' needs a known toolchain_file exactly when its kind is toolchain",
            ),
            expect_equal(
                "a setting tool needs a fallback or target_tool",
                _shape_error({"qmlformat": _SETTING_TOOL}),
                "real aspects: table tool 'qmlformat' needs exactly one of fallback or target_tool",
            ),
            expect_equal(
                "a setting tool takes only one of fallback and target_tool",
                _shape_error({"qmlformat": _SETTING_TOOL | {"fallback": "x", "target_tool": _OWNER}}),
                "real aspects: table tool 'qmlformat' needs exactly one of fallback or target_tool",
            ),
            expect_equal(
                "an upstream tool may typecheck",
                _shape_error({"rustc": {"capabilities": ["typecheck"], "kind": "upstream", "resources": "heavy", "shard": "rust"}}),
                "",
            ),
            expect_equal(
                "a setting tool may carry a fallback",
                _shape_error({"qmlformat": _SETTING_TOOL | {"fallback": "x"}}),
                "",
            ),
            expect_equal(
                "a setting tool may be carried by the target",
                _shape_error({"zig_fmt": _SETTING_TOOL | {"target_tool": _OWNER}}),
                "",
            ),
            expect_equal(
                "a file tool may carry a fallback for an optional pin",
                _shape_error({"biome": _FILE_TOOL | {"fallback": "x"}}),
                "",
            ),
            expect_equal(
                "target_tool stays on setting tools",
                _shape_error({"biome": _FILE_TOOL | {"target_tool": _OWNER}}),
                "real aspects: table tool 'biome' sets target_tool outside the setting kind",
            ),
            expect_equal(
                "a target_tool needs a wrapper owner",
                _shape_error({"qmlformat": _SETTING_TOOL | {"target_tool": True}}),
                "real aspects: table tool 'qmlformat' has no wrapper owner: target_tool must be real_target_tool(rules, defs, tool)",
            ),
            expect_equal(
                "a target_tool owner names its rules, defs and tool",
                _shape_error({"qmlformat": _SETTING_TOOL | {"target_tool": struct(rules = "r", defs = "d")}}),
                "real aspects: table tool 'qmlformat' has no wrapper owner: target_tool must be real_target_tool(rules, defs, tool)",
            ),
            expect_equal(
                "fallback stays off executable tools",
                _shape_error({"biome": _FILE_TOOL | {"kind": "executable", "fallback": "x"}}),
                "real aspects: table tool 'biome' sets fallback outside the setting and file kinds",
            ),
            expect_equal(
                "extra stays on executable tools",
                _shape_error({"biome": _FILE_TOOL | {"extra": "files"}}),
                "real aspects: table tool 'biome' sets extra or run_tool outside the executable kind",
            ),
            expect_equal(
                "run_tool stays on executable tools",
                _shape_error({"biome": _FILE_TOOL | {"run_tool": False}}),
                "real aspects: table tool 'biome' sets extra or run_tool outside the executable kind",
            ),
            expect_equal(
                "jvm_entry stays off file tools",
                _shape_error({"pmd": _FILE_TOOL | {"jvm_entry": _ENTRY}}),
                "real aspects: table tool 'pmd' sets jvm_entry outside the executable kind",
            ),
            expect_equal(
                "an executable tool may set jvm_entry",
                _shape_error({"pmd": _FILE_TOOL | {"jvm_entry": _ENTRY, "kind": "executable"}}),
                "",
            ),
            expect_equal(
                "an unknown extra is rejected",
                _shape_error({"eslint": _FILE_TOOL | {"capabilities": ["lint"], "extra": "all", "kind": "executable"}}),
                "real aspects: table tool 'eslint' names unknown extra 'all'",
            ),
            expect_equal(
                "env entries are string pairs",
                _shape_error({"biome": _FILE_TOOL | {"env": [["PATH"]]}}),
                "real aspects: table tool 'biome' has an env entry that is not a pair of strings",
            ),
            expect_equal(
                "table tools stay inside REAL_ADAPTERS",
                _shape_error({"nope": _FILE_TOOL}),
                "real aspects: table tool 'nope' is outside REAL_ADAPTERS",
            ),
            expect_equal(
                "gofumpt -lang keeps only the Go SDK major and minor version",
                [go_lang_version("1.26.6"), go_lang_version("go1.26.6"), go_lang_version("1.27rc1"), go_lang_version("1.26")],
                ["go1.26", "go1.26", "go1.27", "go1.26"],
            ),
            expect_equal(
                "a package is linted with the version of the nearest go.mod, and at most the version of the SDK",
                [go_lint_version("go1.26", {"": "1.15", "a": "1.22.3", "a/new": "1.30"}, package) for package in ["", "ab", "a", "a/b", "a/new/c"]],
                ["go1.15", "go1.15", "go1.22", "go1.22", "go1.26"],
            ),
            expect_equal(
                "a package outside every go.mod is linted with the version of the SDK",
                [go_lint_version("go1.26", {"a": "1.15"}, "b"), go_lint_version("", {"": "1.15"}, "b")],
                ["go1.26", "go1.15"],
            ),
            expect_equal(
                "go_lang_version leaves an SDK version without a major and minor to its caller to name",
                [go_lang_version("devel go1.27-abc"), go_lang_version("go1"), go_lang_version("1.x"), go_lang_version("x.26")],
                [None, None, None, None],
            ),
            expect_equal(
                "family_section_error accepts a selected capability",
                family_section_error(
                    "toml",
                    "format",
                    ["taplo"],
                    [],
                    _WIRED_FORMAT_TOOLS,
                ),
                "",
            ),
            expect_equal(
                "family_section_error accepts an explicitly disabled capability",
                family_section_error(
                    "toml",
                    "format",
                    [],
                    ["format"],
                    _WIRED_FORMAT_TOOLS,
                ),
                "",
            ),
            expect_equal(
                "family_section_error rejects an omitted capability",
                family_section_error(
                    "toml",
                    "format",
                    [],
                    [],
                    _WIRED_FORMAT_TOOLS,
                ),
                "policy: family 'toml' leaves capability 'format' unconfigured; select tools or disable 'format'",
            ),
            expect_equal(
                "family_section_error rejects a tool with no wired executable",
                family_section_error(
                    "toml",
                    "format",
                    ["yamlfmt"],
                    [],
                    _WIRED_FORMAT_TOOLS,
                ),
                "policy: family 'toml' selects format tool 'yamlfmt' with no wired executable; select one of biome, buildifier, google_java_format, ktfmt, prettier, ruff, rustfmt, taplo or disable 'format'",
            ),
            expect_equal(
                "family_section_error names a tool with no pinned build",
                family_section_error(
                    "text",
                    "lint",
                    ["unbuilt_lint"],
                    [],
                    _WIRED_FORMAT_TOOLS,
                    {"unbuilt_lint": ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]},
                ),
                "policy: family 'text' selects lint tool 'unbuilt_lint', which has no pinned build on linux_arm64, linux_x86_64, macos_arm64, windows_arm64, windows_x86_64; disable 'lint'",
            ),
            expect_equal(
                "family_section_error ignores the unpinned map for other tools",
                family_section_error(
                    "toml",
                    "format",
                    ["taplo"],
                    [],
                    _WIRED_FORMAT_TOOLS,
                    {"unbuilt_lint": ["linux_x86_64"]},
                ),
                "",
            ),
            expect_equal(
                "family_section_error rejects a tool that is wired for another capability",
                family_section_error(
                    "toml",
                    "typecheck",
                    ["taplo"],
                    [],
                    _WIRED_TYPECHECK_TOOLS,
                ),
                "policy: family 'toml' selects typecheck tool 'taplo' with no wired executable; select one of rustc, ty or disable 'typecheck'",
            ),
            expect_equal(
                "filter_pipeline_by_tools scopes shards to allowed tools",
                filter_pipeline_by_tools(
                    [
                        {"classes": ["starlark"], "sources": ["BUILD.bazel"], "tool": "buildifier"},
                        {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "clippy"},
                    ],
                    ["buildifier"],
                ),
                [
                    {"classes": ["starlark"], "sources": ["BUILD.bazel"], "tool": "buildifier"},
                ],
            ),
            expect_equal(
                "ordered_pipeline_paths unions real stage sources",
                ordered_pipeline_paths([
                    {"classes": ["rust"], "sources": ["src/main.rs", "src/lib.rs"], "tool": "clippy"},
                    {"classes": ["starlark"], "sources": ["BUILD.bazel", "src/lib.rs"], "tool": "buildifier"},
                ]),
                ["BUILD.bazel", "src/lib.rs", "src/main.rs"],
            ),
            expect_equal(
                "prune_tool_generated_sources keeps non-target tools untouched",
                prune_tool_generated_sources(
                    [
                        {"classes": ["rust"], "sources": ["src/gen.rs", "src/lib.rs"], "tool": "rustfmt"},
                        {"classes": ["rust"], "sources": ["src/gen.rs"], "tool": "clippy"},
                    ],
                    {"src/gen.rs": True},
                    "rustfmt",
                ),
                [
                    {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "rustfmt"},
                    {"classes": ["rust"], "sources": ["src/gen.rs"], "tool": "clippy"},
                ],
            ),
            expect_equal(
                "real_request_stage keeps tool classes and sources as fields",
                real_request_stage("ruff", ["python"], ["a.py", "b.py"]),
                {"classes": ["python"], "sources": ["a.py", "b.py"], "tool": "ruff"},
            ),
            expect_equal(
                "check_only_sources keeps the paths of the stage whose class the tool only checks",
                check_only_sources(
                    {"classes": ["markdown", "php"], "sources": ["a.md", "a.php"], "tool": "typos"},
                    {
                        "markdown": [struct(short_path = "a.md")],
                        "php": [struct(short_path = "a.php"), struct(short_path = "generated.php")],
                    },
                    ["php", "ruby"],
                ),
                ["a.php"],
            ),
            expect_equal(
                "check_only_classes names the classes a tool only checks",
                check_only_classes([
                    struct(id = "mixed", adapters = {"lint": ["markdown", "php"]}, support = [
                        {"capability": "lint", "classes": ["markdown"], "fix": "supported"},
                        {"capability": "lint", "classes": ["php"], "fix": "check_only"},
                    ]),
                    struct(id = "checker", adapters = {"lint": ["php"]}, support = [
                        {"capability": "lint", "classes": ["php"], "fix": "check_only"},
                    ]),
                ]),
                {"mixed": {"lint": ["php"]}, "checker": {"lint": ["php"]}},
            ),
            expect_equal(
                "real_request_mapping keeps workspace and exec as fields",
                real_request_mapping("a.py", "exec/a.py"),
                {"exec": "exec/a.py", "workspace": "a.py"},
            ),
            expect_equal(
                "real_request_tool_file keeps mirror rel and exec as fields",
                real_request_tool_file("ruff.toml", "exec/ruff.toml"),
                {"exec": "exec/ruff.toml", "mirror_rel": "ruff.toml"},
            ),
            expect_equal(
                "real_request_tool_env keeps keys and values with delimiters intact",
                real_request_tool_env("RUNFILES_DIR", "a=b;c,d"),
                {"key": "RUNFILES_DIR", "value": "a=b;c,d"},
            ),
            expect_equal(
                "real_request_tool omits unset binary config and edition",
                real_request_tool(upstream = ["out/clippy.diag"]),
                {"env": [], "files": [], "upstream": ["out/clippy.diag"]},
            ),
            expect_equal(
                "real_request_tool carries a dialect only when set",
                real_request_tool(binary_path = "bin/sqlfluff", dialect = "postgresql"),
                {"binary": "bin/sqlfluff", "dialect": "postgresql", "env": [], "files": [], "upstream": []},
            ),
            expect_equal(
                "real_request_tool carries search lists only when set",
                real_request_tool(binary_path = "bin/ty", search_lists = [{"keys": "out/imports.txt", "list": "out/search.txt"}]),
                {"binary": "bin/ty", "env": [], "files": [], "search_lists": [{"keys": "out/imports.txt", "list": "out/search.txt"}], "upstream": []},
            ),
            expect_equal(
                "sql_dialect_error accepts a matching suffix and ignores unknown segments",
                [
                    sql_dialect_error(["a.postgresql.sql", "b.sql", "foo.v2.sql"], "postgresql"),
                    sql_dialect_error(["a.mysql.sql"], "postgresql"),
                ],
                [None, "a.mysql.sql has the mysql dialect suffix but dialect = postgresql"],
            ),
            expect_equal(
                "real_request_tool keeps a declared binary",
                real_request_tool(
                    binary_path = "bin/ruff",
                    config_rel = "ruff.toml",
                    edition = None,
                    files = [real_request_tool_file("ruff.toml", "exec/ruff.toml")],
                    env = [real_request_tool_env("KEY", "1")],
                    upstream = [],
                ),
                {
                    "binary": "bin/ruff",
                    "config": "ruff.toml",
                    "env": [{"key": "KEY", "value": "1"}],
                    "files": [{"exec": "exec/ruff.toml", "mirror_rel": "ruff.toml"}],
                    "upstream": [],
                },
            ),
            expect_equal(
                "real_request_doc pins schema version one without a scratch parent",
                real_request_doc(
                    "//pkg:target",
                    "lint",
                    [real_request_stage("ruff", ["python"], ["a.py"])],
                    [real_request_mapping("a.py", "exec/a.py")],
                    [],
                    [],
                    {"ruff": real_request_tool(binary_path = "bin/ruff")},
                ),
                {
                    "capability": "lint",
                    "producer": "//pkg:target",
                    "resolves": [],
                    "schema_version": 1,
                    "siblings": [],
                    "sources": [{"exec": "exec/a.py", "workspace": "a.py"}],
                    "stages": [{"classes": ["python"], "sources": ["a.py"], "tool": "ruff"}],
                    "tools": {"ruff": {"binary": "bin/ruff", "env": [], "files": [], "upstream": []}},
                },
            ),
            expect_equal(
                "real_request_doc writes unsafe_fixes only when set",
                [
                    real_request_doc("//pkg:target", "lint", [], [], [], [], {}, unsafe_fixes = unsafe).get("unsafe_fixes")
                    for unsafe in [False, True]
                ],
                [None, True],
            ),
            expect_equal(
                "real_request_doc carries an explicit scratch parent",
                real_request_doc(
                    "//pkg:target",
                    "lint",
                    [real_request_stage("ruff", ["python"], ["a.py"])],
                    [real_request_mapping("a.py", "exec/a.py")],
                    [],
                    [],
                    {"ruff": real_request_tool(binary_path = "bin/ruff")},
                    scratch_parent = "/tmp/scratch",
                )["scratch_parent"],
                "/tmp/scratch",
            ),
            expect_equal(
                "real_request_doc round-trips unusual filenames through json",
                json.decode(json.encode(real_request_doc(
                    "//pkg:target",
                    "lint",
                    [real_request_stage(
                        "ruff",
                        ["python"],
                        ["a,b.py", "a;b.py", "a=b.py", "a b.py", "dir=x/a;b,c.py"],
                    )],
                    [
                        real_request_mapping("a,b.py", "exec/0.py"),
                        real_request_mapping("a;b.py", "exec/1.py"),
                        real_request_mapping("a=b.py", "exec/2.py"),
                        real_request_mapping("a b.py", "exec/3.py"),
                        real_request_mapping("dir=x/a;b,c.py", "exec/4.py"),
                    ],
                    [],
                    [],
                    {"ruff": real_request_tool(
                        binary_path = "bin/ruff",
                        config_rel = "ruff,;=.toml",
                        files = [real_request_tool_file("conf,ig/x=y.toml", "exec/conf.toml")],
                        env = [real_request_tool_env("EXTRA", "a=b;c,d")],
                    )},
                ))),
                real_request_doc(
                    "//pkg:target",
                    "lint",
                    [real_request_stage(
                        "ruff",
                        ["python"],
                        ["a,b.py", "a;b.py", "a=b.py", "a b.py", "dir=x/a;b,c.py"],
                    )],
                    [
                        real_request_mapping("a,b.py", "exec/0.py"),
                        real_request_mapping("a;b.py", "exec/1.py"),
                        real_request_mapping("a=b.py", "exec/2.py"),
                        real_request_mapping("a b.py", "exec/3.py"),
                        real_request_mapping("dir=x/a;b,c.py", "exec/4.py"),
                    ],
                    [],
                    [],
                    {"ruff": real_request_tool(
                        binary_path = "bin/ruff",
                        config_rel = "ruff,;=.toml",
                        files = [real_request_tool_file("conf,ig/x=y.toml", "exec/conf.toml")],
                        env = [real_request_tool_env("EXTRA", "a=b;c,d")],
                    )},
                ),
            ),
            expect_equal(
                "real_request_doc carries a large source set in order",
                [source["workspace"] for source in json.decode(json.encode(real_request_doc(
                    "//pkg:target",
                    "lint",
                    [real_request_stage(
                        "ruff",
                        ["python"],
                        ["src/file" + str(index) + ".py" for index in range(500)],
                    )],
                    [
                        real_request_mapping("src/file" + str(index) + ".py", "exec/src/file" + str(index) + ".py")
                        for index in range(500)
                    ],
                    [],
                    [],
                    {"ruff": real_request_tool(binary_path = "bin/ruff")},
                )))["sources"]],
                ["src/file" + str(index) + ".py" for index in range(500)],
            ),
        ],
    )

def _request_files(env):
    inputs = []
    for action in analysistest.target_under_test(env).actions:
        if action.mnemonic == "DxQualityParse":
            inputs += action.inputs.to_list()
    return inputs

def _request_inputs(env):
    return [f.basename for f in _request_files(env)]

def _rmeta_request_impl(ctx):
    """Checks the rustc request of a library without Clippy lists the hollow _meta.rlib.rustc-output file."""
    env = analysistest.begin(ctx)
    names = [n for n in _request_inputs(env) if n.endswith(".rustc-output")]
    asserts.equals(env, 1, len(names), "want one rustc output input: " + str(names))
    if len(names) == 1:
        asserts.true(env, names[0].endswith("_meta.rlib.rustc-output"), "unexpected file: " + names[0])
    return analysistest.end(env)

def _full_request_impl(env, target):
    """Checks a library without Clippy reads its real compile's diagnostics in one parse action and is not checked twice."""
    asserts.equals(env, [], [a.mnemonic for a in target.actions if a.mnemonic == "RustcCheck"], "crate checked twice")
    quality = [a for a in target.actions if a.mnemonic.startswith("DxRealQuality") or a.mnemonic in ["DxQualityPlan", "DxQualityParse"]]
    asserts.equals(env, ["DxQualityParse"], [a.mnemonic for a in quality], "reading upstream diagnostics takes more than one action")
    names = [n for n in _request_inputs(env) if n.endswith(".rustc-output")]
    asserts.equals(env, 1, len(names), "want one rustc output input: " + str(names))
    if len(names) == 1:
        asserts.false(env, names[0].endswith("_meta.rlib.rustc-output"), "unexpected hollow metadata output: " + names[0])

def _clippy_request_impl(env, target):
    """Checks a library or proc-macro that Clippy checks reads the Clippy diagnostics in one parse action and is not checked twice."""
    asserts.equals(env, [], [a.mnemonic for a in target.actions if a.mnemonic == "RustcCheck"], "crate checked twice")
    quality = [a for a in target.actions if a.mnemonic.startswith("DxRealQuality") or a.mnemonic in ["DxQualityPlan", "DxQualityParse"]]
    asserts.equals(env, ["DxQualityParse"], [a.mnemonic for a in quality], "reading upstream diagnostics takes more than one action")
    requested = _request_files(env)
    asserts.equals(env, [], [f.basename for f in requested if f.basename.endswith(".rustc-output")], "rustc output requested")
    asserts.true(env, target[DxClippyInfo].diagnostics[0] in requested, "request does not read the Clippy diagnostics")

def _check_request_impl(env, target):
    """Checks a crate without a pipelined metadata build is typechecked by one metadata-only rustc action."""
    check = [a for a in target.actions if a.mnemonic == "RustcCheck"]
    asserts.equals(env, 1, len(check), "want one RustcCheck action")
    requested = _request_files(env)
    asserts.equals(env, [], [f.basename for f in requested if f.basename.endswith(".rustc-output")], "full rustc output requested")
    if len(check) == 1:
        asserts.true(env, "--emit=dep-info,metadata" in check[0].argv, "not metadata only: %s" % check[0].argv)
        asserts.equals(env, [], [f.basename for f in check[0].inputs.to_list() if f.extension == "rlib" and not f.basename.endswith("_meta.rlib") and f.owner.workspace_name == ""], "workspace rlib inputs")
        asserts.true(env, check[0].outputs.to_list()[0] in requested, "request does not read the RustcCheck diagnostics")

def _request_settings(pipelined):
    return {
        str(Label("@rules_rust//rust/settings:pipelined_compilation")): pipelined,
        str(Label("@rules_rust//rust/settings:rustc_output_diagnostics")): True,
    }

_rmeta_request_test = platform_analysistest(
    _rmeta_request_impl,
    config_settings = _request_settings(True),
    extra_target_under_test_aspects = [real_typecheck_aspect, real_rust_typecheck_aspect],
)

_full_request_test = platform_target_test(
    _full_request_impl,
    config_settings = _request_settings(True),
    extra_target_under_test_aspects = [real_typecheck_aspect, real_rust_typecheck_aspect],
)

_clippy_request_test = platform_target_test(
    _clippy_request_impl,
    config_settings = _request_settings(True),
    extra_target_under_test_aspects = [real_typecheck_aspect, real_rust_typecheck_aspect],
)

_check_request_test = platform_target_test(
    _check_request_impl,
    config_settings = _request_settings(True),
    extra_target_under_test_aspects = [real_typecheck_aspect, real_rust_typecheck_aspect],
)

def rustc_request_analysis_tests(name):
    """Instantiates the rustc request input tests as one suite."""
    _rmeta_request_test(
        name = name + "_pipelined",
        size = "small",
        target_under_test = "//core/quality/testdata:fixture_upstream_rust_noclippy",
    )
    _clippy_request_test(
        name = name + "_clippy",
        size = "small",
        target_under_test = "//core/quality/testdata:fixture_upstream_rust",
    )
    _full_request_test(
        name = name + "_unpipelined",
        size = "small",
        target_under_test = "//core/quality/testdata:fixture_upstream_rust_unpipelined",
    )
    _check_request_test(
        name = name + "_binary",
        size = "small",
        target_under_test = "//core/quality/testdata:fixture_upstream_rust_bin_noclippy",
    )
    _clippy_request_test(
        name = name + "_proc_macro",
        size = "small",
        target_under_test = "//core/quality/testdata:fixture_upstream_rust_proc_macro",
    )
    native.test_suite(name = name, tests = [name + "_pipelined", name + "_unpipelined", name + "_clippy", name + "_binary", name + "_proc_macro"])

def _unsupported_platform_impl(env, target):
    """Checks hlint on an exec platform without a pin analyzes and drops its stage with a note."""
    groups = target[OutputGroupInfo]
    asserts.equals(env, 1, len(groups.dx_skips.to_list()), "want one skip note")
    asserts.equals(env, [], groups.dx_results.to_list(), "the stage of the unavailable tool should be dropped")

UNSUPPORTED_PLATFORM_CONFIG = "foreign_exec_tools"

_unsupported_platform_test = target_test(_unsupported_platform_impl)

_unsupported_platform_coverage_test = target_test(
    _unsupported_platform_impl,
    config_settings = coverage_subject_settings(),
)

_haskell_subject = config_subject_rule([real_haskell_lint_aspect], [OutputGroupInfo])
_ocaml_subject = config_subject_rule([real_ocaml_lint_aspect], [OutputGroupInfo])

def _marked_tool_impl(env, target):
    """Checks the tool alias resolves to the unavailable stub on the forced platform."""
    asserts.true(env, DxUnavailableToolInfo in target, "want DxUnavailableToolInfo")

_marked_tool_subject = platform_subject_rule([], [DxUnavailableToolInfo])

_marked_tool_test = target_test(_marked_tool_impl)

def _resolved_stub_impl(env, target):
    """Checks a shipped tool without a build for its execution platform resolves to our message, not to a toolchain error."""
    binary = target[DxQualityToolInfo].binary
    asserts.equals(env, "zanuda", binary[DxUnavailableToolInfo].tool)
    asserts.true(env, binary[DxUnavailableToolInfo].message.startswith("not supported on windows_x86_64. Reason: "), "got " + binary[DxUnavailableToolInfo].message)

_resolved_stub_test = target_test(_resolved_stub_impl)

def unsupported_platform_analysis_tests(name):
    """Instantiates the forced unsupported platform analysis test as one suite; the tests on a real foreign exec platform run under --//config:cross_tests only."""
    _haskell_subject(
        name = name + "_hlint_windows_arm64_subject",
        config = UNSUPPORTED_PLATFORM_CONFIG,
        tags = ["manual"],
        target = "//core/quality/testdata/haskell_owned:clean",
        testonly = True,
    )
    _unsupported_platform_test(
        name = name + "_hlint_windows_arm64",
        size = "small",
        target_compatible_with = cross_tests_compatible_with(),
        target_under_test = name + "_hlint_windows_arm64_subject",
    )
    _marked_tool_subject(
        name = name + "_zanuda_tool_subject",
        platform = str(Label("//tools/platforms:linux_riscv64")),
        tags = ["manual"],
        target = "//ocaml/private/quality:zanuda_tool",
        testonly = True,
    )
    _marked_tool_test(
        name = name + "_zanuda_tool",
        size = "small",
        target_under_test = name + "_zanuda_tool_subject",
    )
    _marked_tool_subject(
        name = name + "_swift_format_tool_subject",
        platform = str(Label("//tools/platforms:linux_riscv64")),
        tags = ["manual"],
        target = "//swift/private/tools:swift_format",
        testonly = True,
    )
    _marked_tool_test(
        name = name + "_swift_format_tool",
        size = "small",
        target_under_test = name + "_swift_format_tool_subject",
    )
    _ocaml_subject(
        name = name + "_zanuda_windows_subject",
        config = UNSUPPORTED_PLATFORM_CONFIG,
        tags = ["manual"],
        target = "//core/quality/testdata/ocaml_owned:clean",
        testonly = True,
    )
    _unsupported_platform_test(
        name = name + "_zanuda_windows",
        size = "small",
        target_compatible_with = cross_tests_compatible_with(),
        target_under_test = name + "_zanuda_windows_subject",
    )
    _unsupported_platform_coverage_test(
        name = name + "_zanuda_windows_coverage",
        size = "small",
        target_compatible_with = cross_tests_compatible_with(),
        target_under_test = name + "_zanuda_windows_subject",
    )
    _resolved_stub_test(
        name = name + "_resolved_stub",
        size = "small",
        target_compatible_with = cross_tests_compatible_with(),
        target_under_test = "//core/quality/testdata:zanuda_windows_x86_64_tool",
    )
    native.test_suite(name = name, tests = [name + "_hlint_windows_arm64", name + "_resolved_stub", name + "_zanuda_tool", name + "_swift_format_tool", name + "_zanuda_windows", name + "_zanuda_windows_coverage"])
