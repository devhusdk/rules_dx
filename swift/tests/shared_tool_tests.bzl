"""Analysis test that a tool a Swift target runs is the one every other target runs."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//swift/private:defs.bzl", "swift_platforms_transition")
load("//swift/private/platforms:settings.bzl", "SWIFT_PLATFORM_ATTRS")

visibility("private")

_ToolInfo = provider(doc = "The tool an action would run.", fields = {"path": "Path of the tool, which names its configuration."})

def _tool_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.write(out, "", is_executable = True)
    return [DefaultInfo(executable = out)]

_tool = rule(
    implementation = _tool_impl,
    doc = "A tool that is built.",
    executable = True,
)

def _user_impl(ctx):
    return [_ToolInfo(path = ctx.executable.tool.path)]

_user = rule(
    implementation = _user_impl,
    doc = "Reports the tool its actions run.",
    attrs = {
        "tool": attr.label(cfg = "exec", executable = True, mandatory = True, doc = "Tool the target runs."),
    },
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    expected = analysistest.target_under_test(env)[_ToolInfo].path
    for user in ctx.attr.swift_user:
        asserts.equals(env, expected, user[_ToolInfo].path)
    return analysistest.end(env)

_test = analysistest.make(
    _test_impl,
    attrs = SWIFT_PLATFORM_ATTRS | {
        "swift_user": attr.label(cfg = swift_platforms_transition, mandatory = True, providers = [_ToolInfo], doc = "The target under test, built as a dependency of a Swift target."),
    },
)

def swift_shared_tool_test(name, size):
    """Declares a test that a target runs the same tool on its own and below a Swift target."""
    _tool(name = name + "_tool", testonly = True)
    _user(name = name + "_user", testonly = True, tool = ":" + name + "_tool")
    _test(
        name = name,
        size = size,
        swift_platforms = [str(Label("//swift/private/platforms:linux_" + cpu)) for cpu in ["aarch64", "x86_64"]],
        swift_user = ":" + name + "_user",
        target_under_test = ":" + name + "_user",
    )
