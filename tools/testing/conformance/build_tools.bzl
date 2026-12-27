"""Fails when a plain build of a target reaches a quality tool that the test does not expect."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//config:tool_defaults.bzl", "HELPER_DEFAULTS", "RESOLVED_TOOLS", "TOOL_DEFAULTS", "TOOL_FALLBACKS", "carried_tool")
load("//core/quality:quality_tool.bzl", "DxQualityToolInfo")
load("//core/quality:workspace_repo.bzl", "flag_tools")
load("//core/testing:reached.bzl", "ReachedLabelsInfo", "reached_labels_aspect", "rule_deps")

visibility("private")

_TOOL_TOOLCHAINS = {name: Label("//config/toolchains:" + name) for name in RESOLVED_TOOLS}

_TOOL_LABELS = {name: Label(label) for name, label in (HELPER_DEFAULTS | TOOL_DEFAULTS | TOOL_FALLBACKS).items()}

_ReachedToolsInfo = provider(
    doc = "What a target and the targets below it reach.",
    fields = {"tools": "The quality tools whose toolchains the targets resolve."},
)

def _reached_impl(_target, ctx):
    toolchains = getattr(ctx.rule, "toolchains", None) or {}
    return [_ReachedToolsInfo(tools = depset(
        [name.removesuffix("_fallback") for name, toolchain in _TOOL_TOOLCHAINS.items() if toolchain in toolchains],
        transitive = [dep[_ReachedToolsInfo].tools for dep in rule_deps(ctx) if _ReachedToolsInfo in dep],
    ))]

_reached = aspect(
    implementation = _reached_impl,
    doc = "Collects the quality tools that a target reaches.",
    attr_aspects = ["*"],
    required_aspect_providers = [[]],
    toolchains_aspects = [str(toolchain) for toolchain in _TOOL_TOOLCHAINS.values()],
)

def _build_tools_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    labels = {label: True for label in target[ReachedLabelsInfo].labels.to_list()}
    tools = {name: True for name in target[_ReachedToolsInfo].tools.to_list()}
    tools.update({name: True for name, label in _TOOL_LABELS.items() if label in labels})
    tools.update({name: True for tool, name in ctx.attr.tools.items() if tool[DxQualityToolInfo].binary.label in labels})
    asserts.equals(env, ctx.attr.expected, sorted(tools))
    return analysistest.end(env)

_build_tools_test = analysistest.make(
    _build_tools_test_impl,
    attrs = {
        "expected": attr.string_list(doc = "The quality tools that a build of the target reaches."),
        "tools": attr.label_keyed_string_dict(
            doc = "The tools to find behind an alias, which an aspect never sees: each target that resolves to one, with the name of the tool.",
            providers = [DxQualityToolInfo],
        ),
    },
    extra_target_under_test_aspects = [reached_labels_aspect, _reached],
)

def _flag_runs(flag, tools):
    return any([tool in tools for tool in flag_tools(flag) or [flag.removeprefix("tool_")]])

def build_tools_test(name, subjects, tools, expected = [], **kwargs):
    """Fails unless a build of the subjects reaches exactly the expected quality tools; tools holds the ids of the tools to find behind an alias too."""
    native.filegroup(
        name = name + "_subject",
        testonly = True,
        srcs = {subject: True for subject in subjects}.keys(),
        visibility = ["//visibility:private"],
    )
    _build_tools_test(
        name = name,
        expected = expected,
        target_under_test = ":" + name + "_subject",
        tools = {carried_tool(flag.removeprefix("tool_")): flag for flag in TOOL_DEFAULTS if _flag_runs(flag, tools)},
        **kwargs,
    )

tool_carrier = rule(
    implementation = lambda _ctx: [DefaultInfo()],
    doc = "Reaches a quality tool in an attribute, as a language rule would.",
    attrs = {"tool": attr.label(allow_files = True, mandatory = True, doc = "The tool.")},
)
