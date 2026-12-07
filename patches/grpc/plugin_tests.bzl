"""Analysis test for the binary a grpc protoc plugin copies on macOS."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")

def _native_plugin_impl(ctx):
    env = analysistest.begin(ctx)
    inputs = [f.short_path for action in analysistest.target_actions(env) for f in action.inputs.to_list()]
    asserts.true(env, len(inputs) > 0, "the plugin genrule must copy a binary")
    for path in inputs:
        asserts.false(env, "_universal" in path, "the macOS plugin copies a universal binary, which needs a lipo toolchain: " + path)
    return analysistest.end(env)

_native_plugin_test = platform_analysistest(
    _native_plugin_impl,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:macos_arm64"))},
)

def grpc_plugin_tests(name, target):
    """Asserts a grpc protoc plugin analyzed for macOS copies its native binary, not a lipo universal binary."""
    _native_plugin_test(name = name, size = "small", target_under_test = target)
