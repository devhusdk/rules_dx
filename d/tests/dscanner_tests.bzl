"""Analysis test that the D lint aspect analyses on a linux_riscv64 host, which has no D toolchain."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//core/testing:source_free_subject.bzl", "source_free_subject")
load("//d/private/quality:d.bzl", "real_d_lint_aspect")

visibility("private")

_HOST = str(Label("//tools/platforms:linux_riscv64"))

_test = platform_analysistest(
    lambda ctx: analysistest.end(analysistest.begin(ctx)),
    config_settings = {
        "//command_line_option:extra_execution_platforms": [_HOST],
        "//command_line_option:platforms": [_HOST],
    },
    extra_target_under_test_aspects = [real_d_lint_aspect],
    cross_tests = True,
)

def dscanner_tests(name):
    """Applies the real D lint aspect to a target built and executed on linux_riscv64, under --//config:cross_tests only."""
    source_free_subject(name = name + "_subject", tags = ["manual"])
    _test(name = name, target_compatible_with = cross_tests_compatible_with(), target_under_test = ":" + name + "_subject")
