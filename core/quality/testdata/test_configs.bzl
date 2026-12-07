"""Build settings of every quality test configuration."""

load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load(":clippy_flags.bzl", "CLIPPY_FLAGS")

visibility("private")

MAX_TEST_CONFIGS = 26

_TOOL_DEFAULTS = {"//config:" + name: "//config" + label if label.startswith(":") else label for name, label in TOOL_DEFAULTS.items()}

_TOOL_OVERRIDES = dict(_TOOL_DEFAULTS, **{
    "//config:tool_dart": "//dart/private/tools:dart",
    "//config:tool_govet": "//go/private/tools/analysis/dx_go:dx_errcheck",
    "//config:tool_julia_format": "//julia/private/tools:julia_format",
    "//config:tool_perltidy": "//perl/private/tools:perltidy",
    "//config:tool_qmlformat": "@dx_qt//:qmlformat",
    "//config:tool_swift_format": "//swift/private/tools:swift_format",
    "//config:tool_swift_lint": "//swift/private/tools:swift_format",
    "//config:tool_zig_ast_check": "//zig/private/tools:zig",
    "//config:tool_zig_fmt": "//zig/private/tools:zig",
})

def _config(policy, compiler = "llvm", clippy_flags = [], tools = {}, breaking_against = "//config:buf_breaking_none"):
    """Returns the full settings of one configuration."""
    settings = {
        "//cc:compiler": compiler,
        "//config:buf_breaking_against": str(Label(breaking_against)),
        "//config:workspace": str(Label(policy)),
        "@rules_rust//rust/settings:clippy_flag": clippy_flags,
        "@rules_rust//rust/settings:clippy_output_diagnostics": True,
        "@rules_rust//rust/settings:extra_rustc_flag": [],
        "@rules_rust//rust/settings:extra_rustc_flags": [],
        "@rules_rust//rust/settings:rustc_output_diagnostics": True,
    }
    for flag, tool in dict(_TOOL_DEFAULTS, **tools).items():
        settings[flag] = str(Label(tool))
    return settings

_CC_SYNTAX = "//core/quality/testdata/clang_syntax:cc_syntax_policy"
_CC_TIDY = "//core/quality/testdata/clang_syntax:cc_tidy_policy"
_SHARED = "//core/quality/tests/fixtures/consumer_policy:shared_policy"

TEST_CONFIGS = {
    "buf_breaking_image": _config(_SHARED, breaking_against = "//core/quality/tests/fixtures/buf_breaking:base.binpb"),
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
    "default": _config("//config:default_workspace_policy"),
    "generated": _config("//core/quality/tests/fixtures/generated_policy:policy"),
    "objc": _config("//core/quality/testdata/clang_syntax:objc_policy"),
    "ruff_alternate": _config("//config:default_workspace_policy", tools = {"//config:tool_ruff": "//core/quality/testdata:alternate_ruff"}),
    "ruff_empty": _config("//config:default_workspace_policy", tools = {"//config:tool_ruff": "//core/quality/testdata:no_ruff"}),
    "ruff_pair": _config("//config:default_workspace_policy", tools = {"//config:tool_ruff": "//core/quality/testdata:two_ruffs"}),
    "ruff_policy": _config("//config:default_workspace_policy", tools = {"//config:tool_ruff": "//core/quality:fixture_policy"}),
    "shared_clippy": _config(_SHARED, clippy_flags = CLIPPY_FLAGS),
    "tool_overrides": _config(_SHARED, tools = _TOOL_OVERRIDES),
    "typst_lint": _config("//core/quality/testdata/split_sources:typst_lint_policy"),
    "workspace": _config("//.dx:policy"),
}

TEST_CONFIG_SETTINGS = sorted(TEST_CONFIGS["default"].keys())
