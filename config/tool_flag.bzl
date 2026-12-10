"""Declares the quality tool flags and the dx_quality_tool wrappers they accept."""

load("//core/quality:quality_tool.bzl", "dx_quality_tool")
load(":tool_defaults.bzl", "TOOL_DEFAULTS")

visibility(["//config", "//core/quality/testdata"])

TOOL_FALLBACKS = {
    "tool_dart": "//dart/private/tools:dart",
    "tool_julia_format": "//julia/private/tools:julia_format",
    "tool_perltidy": "//perl/private/tools:perltidy",
    "tool_qmlformat": "@dx_qt//:qmlformat_tool",
    "tool_swift_format": "//swift/private/tools:swift_format",
    "tool_swift_lint": "//swift/private/tools:swift_format",
    "tool_zig_ast_check": "//zig/private/tools:zig",
    "tool_zig_fmt": "//zig/private/tools:zig",
}

def tool_flag_default(name):
    """The dx_quality_tool the tool flag name defaults to."""
    return Label("//config:" + name + "_default")

def quality_tool_flag(name):
    """Declares the label_flag name, defaulting to a dx_quality_tool of its TOOL_DEFAULTS binary."""
    dx_quality_tool(name = name + "_default", binary = TOOL_DEFAULTS[name])
    native.label_flag(name = name, build_setting_default = tool_flag_default(name), scope = "target")

def quality_tool_fallbacks():
    """Declares <flag>_fallback, a dx_quality_tool of the rules_dx-built tool, for each flag whose default carries none."""
    for name, binary in TOOL_FALLBACKS.items():
        dx_quality_tool(name = name + "_fallback", binary = binary)
