"""analysistest.make that gives the configured platforms a label edge."""

load("@bazel_skylib//lib:dicts.bzl", "dicts")
load("@bazel_skylib//lib:unittest.bzl", "analysistest")

visibility("public")

_OPTIONS = [
    "//command_line_option:platforms",
    "//command_line_option:extra_execution_platforms",
    "//command_line_option:host_platform",
]

def _canonical(value):
    if not value.startswith("@"):
        fail("platform_analysistest: platform %r is not canonical; pass str(Label(...)) so it resolves in the caller's repo" % value)
    return value

def platform_analysistest(impl, config_settings = {}, attrs = {}, **kwargs):
    """Like analysistest.make, plus a hidden `_platforms` attr so rdeps of each configured platform reaches the test."""
    platforms = []
    for option in _OPTIONS:
        value = config_settings.get(option, [])
        for platform in [value] if type(value) == "string" else value:
            if _canonical(platform) not in platforms:
                platforms.append(platform)
    edges = {}
    if platforms:
        edges["_platforms"] = attr.label_list(default = [Label(platform) for platform in platforms], providers = [platform_common.PlatformInfo])
    return analysistest.make(impl, attrs = dicts.add(attrs, edges), config_settings = config_settings, **kwargs)
