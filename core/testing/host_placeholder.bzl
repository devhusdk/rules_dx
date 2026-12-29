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
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:linux_riscv64"))},
)

def host_placeholder_test(name, tool, placeholder):
    """Checks the tool resolves to the placeholder on linux_riscv64."""
    _test(name = name, size = "small", target_under_test = tool, placeholder = placeholder, testonly = True)
