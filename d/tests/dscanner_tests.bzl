"""Analysis test that the D lint aspect analyses on a macOS x86_64 host, which has no D toolchain."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//d/private/quality:d.bzl", "real_d_lint_aspect")

_HOST = str(Label("//core/platforms:macos_x86_64_host"))

_test = platform_analysistest(
    lambda ctx: analysistest.end(analysistest.begin(ctx)),
    config_settings = {
        "//command_line_option:extra_execution_platforms": [_HOST],
        "//command_line_option:platforms": [_HOST],
    },
    extra_target_under_test_aspects = [real_d_lint_aspect],
)

def dscanner_tests(name):
    """Applies the real D lint aspect to a target built and executed on macOS x86_64."""
    native.filegroup(name = name + "_subject", tags = ["manual"])
    _test(name = name, target_under_test = ":" + name + "_subject")
