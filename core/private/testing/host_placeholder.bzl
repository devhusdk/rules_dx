"""Proof that a tool label still resolves on a host that has no real tool."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility("//...")

def _impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.placeholder, analysistest.target_under_test(env).label.name)
    return analysistest.end(env)

_test = platform_analysistest(
    _impl,
    attrs = {"placeholder": attr.string(mandatory = True)},
    config_settings = {"//command_line_option:platforms": str(Label("//core/platforms:macos_x86_64_host"))},
)

def host_placeholder_test(name, tool, placeholder):
    """Checks `tool` analyses on macOS x86_64 and resolves to the target named `placeholder`."""
    _test(name = name, target_under_test = tool, placeholder = placeholder, testonly = True)
