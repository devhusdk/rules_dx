"""analysistest.make that gives the configured platforms a label edge."""

load("@bazel_skylib//lib:dicts.bzl", "dicts")
load("@bazel_skylib//lib:unittest.bzl", "analysistest")

visibility("public")

_PLATFORMS = "//command_line_option:platforms"

def platform_analysistest(impl, config_settings = {}, attrs = {}, **kwargs):
    """Like analysistest.make, plus a hidden `_platforms` attr so rdeps of each platform reaches the test."""
    platforms = config_settings.get(_PLATFORMS, [])
    if type(platforms) == "string":
        platforms = [platforms]
    edges = {}
    if platforms:
        edges["_platforms"] = attr.label_list(default = [Label(platform) for platform in platforms], providers = [platform_common.PlatformInfo])
    return analysistest.make(impl, attrs = dicts.add(attrs, edges), config_settings = config_settings, **kwargs)
