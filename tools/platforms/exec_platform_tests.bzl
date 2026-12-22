"""Analysis tests that the Windows preset's execution platforms load."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility("private")

_PRESET = {
    "//command_line_option:extra_execution_platforms": [
        str(Label("//tools/platforms:windows_msvc_host")),
        str(Label("//tools/platforms:host")),
    ],
    "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64")),
}

def _loads_impl(ctx):
    env = analysistest.begin(ctx)
    return analysistest.end(env)

_plain_test = platform_analysistest(_loads_impl, config_settings = _PRESET)

def exec_platform_tests(name):
    """Declares a test that a target analyzes on the Windows preset's execution platforms."""
    probe = name + "_probe"
    native.filegroup(name = probe, tags = ["manual"])
    _plain_test(name = name + "_plain", target_under_test = ":" + probe, size = "small")
    native.test_suite(name = name, tests = [":" + name + "_plain"])
