"""Build settings of every quality test configuration."""

load("//config:config_flags.bzl", "CONFIG_FLAG_DEFAULTS")
load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load("//config:tool_flag.bzl", "shipped_tool")
load("//core/quality/configs/clippy:flags.bzl", "CLIPPY_FLAGS")

visibility(["//core/quality/testdata"])

MAX_TEST_CONFIGS = 24

_TOOL_DEFAULTS = {"//config:" + name: str(shipped_tool(name)) for name in TOOL_DEFAULTS}

_CONFIG_DEFAULTS = {"//config:" + name: str(Label(label)) for name, label in CONFIG_FLAG_DEFAULTS.items()}

_TESTDATA = "//core/quality/testdata:"

QUALITY_TOOL_WRAPPERS = {
    "alternate_ruff_tool": ":alternate_ruff",
    "no_ruff_tool": ":no_ruff",
    "silent_golint_tool": "//go/tests/fixtures/golint:silent",
    "stamped_shellcheck_tool": ":stamped_shellcheck",
    "two_ruffs_tool": ":two_ruffs",
}

FOREIGN_EXEC_TOOLS = {
    "hlint_macos_x86_64_tool": {"flag": "tool_hlint", "platform": "macos_x86_64"},
    "weeder_macos_x86_64_tool": {"flag": "tool_weeder", "platform": "macos_x86_64"},
    "zanuda_windows_x86_64_tool": {"flag": "tool_zanuda", "platform": "windows_x86_64"},
}

_TOOL_OVERRIDES = dict(_TOOL_DEFAULTS, **{
    "//config:tool_asciidoctor": "//config:tool_asciidoctor_fallback",
    "//config:tool_dart": "//config:tool_dart_fallback",
    "//config:tool_golint": _TESTDATA + "silent_golint_tool",
    "//config:tool_julia_format": "//config:tool_julia_format_fallback",
    "//config:tool_perltidy": "//config:tool_perltidy_fallback",
    "//config:tool_qmlformat": "//config:tool_qmlformat_fallback",
    "//config:tool_swift_format": "//config:tool_swift_format_fallback",
    "//config:tool_swift_lint": "//config:tool_swift_lint_fallback",
    "//config:tool_zig_ast_check": "//config:tool_zig_ast_check_fallback",
    "//config:tool_zig_fmt": "//config:tool_zig_fmt_fallback",
})

def _config(policy, compiler = "", clippy_flags = [], tools = {}, configs = {}, breaking_against = "//config:buf_breaking_none"):
    """Returns the full settings of one configuration."""
    settings = {
        "//cc:compiler": "llvm",
        # Why: //cc:compiler reaches the exec configuration, so each other compiler would build every quality tool again.
        "//cc:target_compiler": compiler,
        "//config:buf_breaking_against": str(Label(breaking_against)),
        "//config:workspace": str(Label(policy)),
        "//rust/private/quality:shipped_clippy_flags": clippy_flags,
        "@rules_rust//rust/settings:clippy_flag": [],
        "@rules_rust//rust/settings:clippy_output_diagnostics": True,
        "@rules_rust//rust/settings:extra_rustc_flag": [],
        "@rules_rust//rust/settings:extra_rustc_flags": [],
        "@rules_rust//rust/settings:rustc_output_diagnostics": True,
    }
    settings.update(_CONFIG_DEFAULTS)
    for flag, config in configs.items():
        settings[flag] = str(Label(config))
    for flag, tool in dict(_TOOL_DEFAULTS, **tools).items():
        settings[flag] = str(Label(tool))
    return settings

_CC_SYNTAX = "//core/quality/testdata/clang_syntax:cc_syntax_policy"
_CC_TIDY = "//core/quality/testdata/clang_syntax:cc_tidy_policy"
_SHARED = "//core/quality/tests/fixtures/consumer_policy:shared_policy"

TEST_CONFIGS = {
    "buf_breaking_two_images": _config(_SHARED, breaking_against = "//core/quality/tests/fixtures/buf_breaking:two_images"),
    "cc_syntax": _config(_CC_SYNTAX),
    "cc_syntax_gcc": _config(_CC_SYNTAX, compiler = "gcc"),
    "cc_syntax_msvc": _config(_CC_SYNTAX, compiler = "msvc"),
    "cc_tidy": _config(_CC_TIDY),
    "cc_tidy_gcc": _config(_CC_TIDY, compiler = "gcc"),
    "cc_tidy_msvc": _config(_CC_TIDY, compiler = "msvc"),
    "consumer_cc_clang_tidy": _config("//core/quality/tests/fixtures/consumer_policy:cc_clang_tidy_policy"),
    "consumer_python_ruff": _config("//core/quality/tests/fixtures/consumer_policy:python_ruff_policy"),
    "consumer_format_off": _config("//core/quality/tests/fixtures/consumer_policy:format_off_policy"),
    "consumer_generated": _config("//core/quality/tests/fixtures/consumer_policy:generated_policy"),
    "shared": _config(_SHARED),
    "shellcheck_path_collision": _config(
        "//config:default_workspace_policy",
        tools = {"//config:tool_shellcheck": _TESTDATA + "stamped_shellcheck_tool"},
        configs = {"//config:config_shellcheck": _TESTDATA + "stamped_shellcheck_config"},
    ),
    "default": _config("//config:default_workspace_policy"),
    "foreign_exec_tools": _config(_SHARED, tools = {"//config:" + tool["flag"]: _TESTDATA + name for name, tool in FOREIGN_EXEC_TOOLS.items()}),
    "generated": _config("//core/quality/tests/fixtures/generated_policy:policy"),
    "objc": _config("//core/quality/testdata/clang_syntax:objc_policy"),
    "opt_in": _config("//core/quality/testdata/split_sources:opt_in_policy"),
    "ruff_alternate": _config("//config:default_workspace_policy", tools = {"//config:tool_ruff": _TESTDATA + "alternate_ruff_tool"}),
    "ruff_empty": _config("//config:default_workspace_policy", tools = {"//config:tool_ruff": _TESTDATA + "no_ruff_tool"}),
    "ruff_pair": _config("//config:default_workspace_policy", tools = {"//config:tool_ruff": _TESTDATA + "two_ruffs_tool"}),
    "ruff_raw": _config("//config:default_workspace_policy", tools = {"//config:tool_ruff": _TESTDATA + "alternate_ruff"}),
    "tool_overrides": _config(_SHARED, clippy_flags = CLIPPY_FLAGS, tools = _TOOL_OVERRIDES, breaking_against = "//core/quality/tests/fixtures/buf_breaking:base.binpb"),
    "workspace": _config("@dx_workspace//:policy", configs = {"//config:config_biome": "@dx_workspace//:biome"}),
}

TEST_CONFIG_SETTINGS = sorted(TEST_CONFIGS["default"].keys())
