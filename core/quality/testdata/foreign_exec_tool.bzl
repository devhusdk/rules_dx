"""Names a shipped quality tool that alone resolves on one foreign execution platform."""

load("//core/quality:quality_tool.bzl", "DxQualityToolInfo")

visibility(["//core/quality/testdata"])

def _exec_platform_transition_impl(_settings, attr):
    return {"//command_line_option:extra_execution_platforms": [str(attr.platform)]}

_exec_platform_transition = transition(
    implementation = _exec_platform_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:extra_execution_platforms"],
)

def _foreign_exec_tool_impl(ctx):
    return [ctx.attr.tool[DxQualityToolInfo]]

foreign_exec_tool = rule(
    implementation = _foreign_exec_tool_impl,
    doc = "Forwards a shipped tool to a --@rules_dx//config:tool_<name> flag, built for platform as the execution platform.",
    cfg = _exec_platform_transition,
    attrs = {
        "platform": attr.label(mandatory = True, providers = [platform_common.PlatformInfo], doc = "Execution platform the tool resolves on."),
        "tool": attr.label(mandatory = True, providers = [DxQualityToolInfo], doc = "The default of the tool's flag."),
    },
)
