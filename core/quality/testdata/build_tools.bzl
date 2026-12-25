"""Fails when a plain build of a target reaches a quality tool."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//config:tool_defaults.bzl", "RESOLVED_TOOLS")

visibility("private")

_TOOL_TOOLCHAINS = {name: Label("//config/toolchains:" + name) for name in RESOLVED_TOOLS}

_ReachedToolsInfo = provider(
    doc = "The quality tools whose toolchains a target and the targets below it resolve.",
    fields = ["tools"],
)

def _targets(value):
    if type(value) == "dict":
        value = value.keys() + value.values()
    return [item for item in (value if type(value) == "list" else [value]) if type(item) == "Target"]

def _reached_tools_impl(_target, ctx):
    toolchains = getattr(ctx.rule, "toolchains", None) or {}
    transitive = [
        dep[_ReachedToolsInfo].tools
        for name in dir(ctx.rule.attr)
        for dep in _targets(getattr(ctx.rule.attr, name))
        if _ReachedToolsInfo in dep
    ]
    return [_ReachedToolsInfo(tools = depset([name for name, toolchain in _TOOL_TOOLCHAINS.items() if toolchain in toolchains], transitive = transitive))]

_reached_tools = aspect(
    implementation = _reached_tools_impl,
    doc = "Collects the quality tools whose toolchains the targets below a target resolve.",
    attr_aspects = ["*"],
    toolchains_aspects = [str(toolchain) for toolchain in _TOOL_TOOLCHAINS.values()],
)

def _build_tools_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.expected, sorted(analysistest.target_under_test(env)[_ReachedToolsInfo].tools.to_list()))
    return analysistest.end(env)

build_tools_test = analysistest.make(
    _build_tools_test_impl,
    attrs = {"expected": attr.string_list(doc = "The quality tools that a build of the target reaches.")},
    extra_target_under_test_aspects = [_reached_tools],
)

tool_carrier = rule(
    implementation = lambda _ctx: [DefaultInfo()],
    doc = "Reaches a quality tool in a private attribute, as a language rule would.",
    attrs = {"_tool": attr.label(default = "//config:tool_shfmt_default")},
)
