"""Declares one quality tool flag and the dx_quality_tool its default names."""

load("//core/quality:quality_tool.bzl", "dx_quality_tool")

visibility(["//config", "//core/quality/testdata"])

def tool_flag_default(name):
    """The dx_quality_tool the tool flag name defaults to."""
    return Label("//config:" + name + "_default")

def quality_tool_flag(name, binary):
    """Declares the label_flag name, defaulting to a dx_quality_tool of binary."""
    dx_quality_tool(name = name + "_default", binary = binary)
    native.label_flag(name = name, build_setting_default = tool_flag_default(name), scope = "universal")
