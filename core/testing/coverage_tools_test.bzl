"""Analysis tests that a test target depends on the prebuilt coverage tools of rules_dx under coverage only."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility(["//cc/tests", "//zig/tests/fixtures/calc"])

_DxToolsInfo = provider("Tools of rules_dx in the dependencies of a target.", fields = ["labels"])

def _targets(value):
    if type(value) == "Target":
        return [value]
    if type(value) == "list":
        return [item for item in value if type(item) == "Target"]
    if type(value) == "dict":
        return [item for item in value.keys() + value.values() if type(item) == "Target"]
    return []

def _is_dx_tool(target, ctx):
    return ctx.rule.kind.startswith("rust_") or "dx_prebuilt" in target.label.repo_name

def _dx_tools_aspect_impl(target, ctx):
    return [_DxToolsInfo(labels = depset(
        [str(target.label)] if _is_dx_tool(target, ctx) else [],
        transitive = [
            dep[_DxToolsInfo].labels
            for name in dir(ctx.rule.attr)
            for dep in _targets(getattr(ctx.rule.attr, name))
            if _DxToolsInfo in dep
        ],
    ))]

_dx_tools_aspect = aspect(implementation = _dx_tools_aspect_impl, attr_aspects = ["*"])

def _tools_impl(ctx):
    env = analysistest.begin(ctx)
    tools = analysistest.target_under_test(env)[_DxToolsInfo].labels.to_list()
    asserts.equals(env, ctx.attr.expected, tools != [], "tools: " + str(tools))
    return analysistest.end(env)

def _tools_test(coverage):
    return platform_analysistest(
        _tools_impl,
        attrs = {"expected": attr.bool(default = coverage)},
        config_settings = {"//command_line_option:collect_code_coverage": coverage},
        extra_target_under_test_aspects = [_dx_tools_aspect],
    )

_plain_tools_test = _tools_test(False)
_coverage_tools_test = _tools_test(True)

def coverage_tools_test(name, target):
    """Asserts target, a test, depends on the tools of rules_dx when it collects coverage and on none in a plain build."""
    _plain_tools_test(name = name + "_plain", size = "small", target_under_test = target)
    _coverage_tools_test(name = name + "_coverage", size = "small", target_under_test = target)
