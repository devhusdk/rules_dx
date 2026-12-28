"""Analysis tests that Gazelle builds for Windows."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest")

visibility("private")

def _builds_impl(ctx):
    return analysistest.end(analysistest.begin(ctx))

def _make(platform):
    return analysistest.make(_builds_impl, config_settings = {
        "//command_line_option:platforms": [str(Label("//tools/platforms:" + platform))],
    })

_windows_x86_64_test = _make("windows_x86_64")
_windows_arm64_test = _make("windows_arm64")

def gazelle_windows_tests(name):
    """Checks that @dx_gazelle//:gazelle passes analysis for Windows."""
    for suffix, rule in [("_x86_64", _windows_x86_64_test), ("_arm64", _windows_arm64_test)]:
        rule(
            name = name + suffix,
            size = "small",
            target_under_test = "@dx_gazelle//:gazelle",
        )
