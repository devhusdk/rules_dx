"""Test that the launcher of a java_binary cross-built for Windows arm64 compiles against the MSVC STL."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core:platform_key.bzl", "target_has")

visibility("private")

_LAUNCHER_TYPE = "@bazel_tools//tools/launcher:launcher_toolchain_type"

_EDGES = ["upstream", "_launcher", "binary"]

_LauncherInfo = provider(
    doc = "How the launcher of a java_binary is compiled.",
    fields = {"msvcstl": "Whether the platform it is compiled for uses the MSVC STL."},
)

def _launcher_impl(_target, ctx):
    if ctx.rule.kind == "cc_binary":
        return [_LauncherInfo(msvcstl = target_has(ctx, ctx.attr._msvcstl))]
    below = []
    for name in _EDGES:
        value = getattr(ctx.rule.attr, name, None)
        below.extend(value if type(value) == "list" else [value])
    if _LAUNCHER_TYPE in ctx.rule.toolchains:
        below.append(ctx.rule.toolchains[_LAUNCHER_TYPE])
    return [dep[_LauncherInfo] for dep in below if dep and _LauncherInfo in dep]

_launcher_aspect = aspect(
    implementation = _launcher_impl,
    doc = "Follows a java_binary to the cc_binary its launcher toolchain compiles.",
    attr_aspects = _EDGES,
    attrs = {"_msvcstl": attr.label(default = "@llvm//constraints/cxxstdlib:msvcstl")},
    toolchains_aspects = [_LAUNCHER_TYPE],
)

def _msvcstl_impl(env, target):
    asserts.true(env, target[_LauncherInfo].msvcstl, "the launcher is not compiled against the MSVC STL")

windows_arm64_launcher_test = platform_target_test(
    _msvcstl_impl,
    config_settings = {"//command_line_option:platforms": [str(Label("//tools/platforms:windows_arm64"))]},
    extra_target_under_test_aspects = [_launcher_aspect],
)
