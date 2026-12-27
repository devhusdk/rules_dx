"""Declares the quality tool flags and the dx_quality_tool wrappers they accept."""

load("@dx_workspace//:defs.bzl", "OFF_TOOL_FLAGS")
load("@dx_workspace//:tool_resolvers.bzl", "TOOL_RESOLVERS")
load("//core/quality:quality_tool.bzl", "check_helper", "dx_quality_tool", "hosted_quality_tool")
load(":tool_defaults.bzl", "HELPER_DEFAULTS", "TOOL_DEFAULTS")

visibility(["//config", "//core/testing", "//java/tests"])

TOOL_HOSTED_JARS = {
    "tool_detekt": "//java/private/quality/tools:detekt_hosted",
    "tool_google_java_format": "//java/private/quality/tools:google_java_format_hosted",
    "tool_ktfmt": "//java/private/quality/tools:ktfmt_hosted",
    "tool_pmd": "//java/private/quality/tools:pmd_hosted",
    "tool_scalafix": "@dx_scala_toolchains//:scalafix_hosted_impl",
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
        hosted_quality_tool(name = name + "_shipped", binary = TOOL_DEFAULTS[name], jars = hosted_jars)
    else:
        dx_quality_tool(name = name + "_shipped", binary = TOOL_DEFAULTS[name])
    TOOL_RESOLVERS[name](name = name + "_default")
    native.label_flag(name = name, build_setting_default = tool_flag_default(name), scope = "target")

def quality_helper(name):
    """Declares the target name that checks reach the HELPER_DEFAULTS target of the same name through."""
    check_helper(name = name + "_shipped", binary = HELPER_DEFAULTS[name])
    TOOL_RESOLVERS[name](name = name)

def resolved_quality_tool(name, binary):
    """Declares the target name that resolves to the dx_quality_tool of binary."""
    dx_quality_tool(name = name + "_shipped", binary = binary)
    TOOL_RESOLVERS[name](name = name)
