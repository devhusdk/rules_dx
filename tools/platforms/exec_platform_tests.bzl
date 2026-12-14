"""Analysis tests that the Windows preset's execution platforms load, with and without its shell flag."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("//core:platform_analysistest.bzl", "platform_analysistest")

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

_shell_test = platform_analysistest(
    _loads_impl,
    config_settings = _PRESET | {"//command_line_option:shell_executable_target": str(Label("//core/msys2:bash"))},
)

def exec_platform_tests(name):
    """Declares tests that a target resolving toolchains on the Windows preset's execution platforms analyzes."""
    probe = name + "_probe"
    native.filegroup(name = probe, tags = ["manual"])
    _plain_test(name = name + "_plain", target_under_test = ":" + probe, size = "small")
    _shell_test(name = name + "_shell", target_under_test = ":" + probe, size = "small")
    native.test_suite(name = name, tests = [":" + name + "_plain", ":" + name + "_shell"])
