"""Names a quality tool that alone resolves on one foreign execution platform."""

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
    return [DxQualityToolInfo(binary = ctx.attr.binary, hosted_jars = None)]

foreign_exec_tool = rule(
    implementation = _foreign_exec_tool_impl,
    doc = "Wraps a tool for a --@rules_dx//config:tool_<name> flag, built for platform as the execution platform.",
    cfg = _exec_platform_transition,
    attrs = {
        "binary": attr.label(allow_files = True, cfg = "exec", mandatory = True, doc = "The tool: an executable target or a single file."),
        "platform": attr.label(mandatory = True, providers = [platform_common.PlatformInfo], doc = "Execution platform the tool resolves on."),
    },
)
