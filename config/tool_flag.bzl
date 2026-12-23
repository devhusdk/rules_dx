"""Declares the quality tool flags and the dx_quality_tool wrappers they accept."""

load("@dx_workspace//:defs.bzl", "OFF_TOOL_FLAGS")
load("//core/quality:quality_tool.bzl", "dx_quality_tool", "hosted_quality_tool")
load(":tool_defaults.bzl", "TOOL_DEFAULTS")

visibility(["//config", "//core/testing"])

TOOL_FALLBACKS = {
    "tool_asciidoctor": "//javascript/private/quality/bin:asciidoctor",
    "tool_dart": "//dart/private/tools:dart",
    "tool_julia_format": "//julia/private/tools:julia_format",
    "tool_perltidy": "//perl/private/tools:perltidy",
    "tool_qmlformat": "@dx_qt//:qmlformat_tool",
    "tool_swift_format": "//swift/private/tools:swift_format",
    "tool_swift_lint": "//swift/private/tools:swift_format",
    "tool_zig_ast_check": "//zig/private/tools:zig",
    "tool_zig_fmt": "//zig/private/tools:zig",
}

TOOL_HOSTED_JARS = {
    "tool_detekt": "//java/private/quality/tools:detekt_hosted",
    "tool_google_java_format": "//java/private/quality/tools:google_java_format_hosted",
    "tool_ktfmt": "//java/private/quality/tools:ktfmt_hosted",
    "tool_pmd": "//java/private/quality/tools:pmd_hosted",
    "tool_scalafix": "//java/private/quality/tools:scalafix_hosted",
    "tool_spotbugs": "//java/private/quality/tools:spotbugs_hosted",
}

def shipped_tool(name):
    """The dx_quality_tool of the TOOL_DEFAULTS binary of the tool flag name."""
    return Label("//config:" + name + "_default")

def tool_flag_default(name):
    """The dx_quality_tool the tool flag name defaults to: off_tool when the workspace runs no tool of its binary."""
    return Label("//config:off_tool") if name in OFF_TOOL_FLAGS else shipped_tool(name)

def quality_tool_flag(name, hosted_jars = None):
    """Declares the label_flag name, defaulting to tool_flag_default; hosted_jars names the jars the JVM host runs the tool from."""
    if hosted_jars:
        hosted_quality_tool(name = name + "_default", binary = TOOL_DEFAULTS[name], jars = hosted_jars)
    else:
        dx_quality_tool(name = name + "_default", binary = TOOL_DEFAULTS[name])
    native.label_flag(name = name, build_setting_default = tool_flag_default(name), scope = "target")
