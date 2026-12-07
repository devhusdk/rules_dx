"""Fails analysis unless the target platform resolves to the expected C and C++ toolchain."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("@bazel_tools//tools/cpp:toolchain_utils.bzl", "find_cpp_toolchain", "use_cpp_toolchain")
load("//core:platform_analysistest.bzl", "platform_analysistest")

APPLE_SUPPORT_TOOLCHAIN_ID = str(Label("@apple_support//toolchain:toolchain"))

def _impl(ctx):
    toolchain_id = find_cpp_toolchain(ctx).toolchain_id
    if toolchain_id != ctx.attr.expected:
        fail("{} resolved the C++ toolchain {}, want {}".format(ctx.label, toolchain_id, ctx.attr.expected))
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, toolchain_id + "\n")
    return DefaultInfo(files = depset([out]))

resolved_cc_toolchain = rule(
    implementation = _impl,
    attrs = {
        "expected": attr.string(mandatory = True),
    },
    fragments = ["cpp"],
    toolchains = use_cpp_toolchain(),
)

def _analyzes_impl(ctx):
    return analysistest.end(analysistest.begin(ctx))

_macos_arm64_analyzes_test = platform_analysistest(
    _analyzes_impl,
    config_settings = {"//command_line_option:platforms": [str(Label("//tools/platforms:macos_arm64"))]},
)

def resolved_cc_toolchain_analyzes_test(name, target):
    """Analyzes `target` for macos_arm64: it must pass or be skipped on a host that cannot resolve the Apple toolchain, never fail."""
    _macos_arm64_analyzes_test(name = name, target_under_test = target)
