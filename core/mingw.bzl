"""Moves builds on Windows from the MSVC ABI to the MinGW (GNU) ABI."""

load("//core:platform.bzl", "platforms_transition")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")
load("//tools/platforms:defs.bzl", "HOST_PLATFORM")

visibility("public")

_MINGW_PLATFORMS = {str(Label("//tools/platforms:windows_msvc_host")): str(Label("//tools/platforms:windows_mingw_host"))} | {
    str(Label("//tools/platforms:" + name)): str(Label("//tools/platforms:" + name + "_no_msvc"))
    for name in HOST_PLATFORMS
    if PLATFORMS[name]["os"] == "windows"
}

_HOST_ALIAS = str(Label("//tools/platforms:host_platform"))

def mingw_platforms(enabled, platforms):
    """Returns the MinGW platforms that replace platforms when enabled, or None to keep them."""
    platforms = [str(HOST_PLATFORM) if p == _HOST_ALIAS else p for p in platforms]
    if not enabled or not [p for p in platforms if p in _MINGW_PLATFORMS]:
        return None
    return [_MINGW_PLATFORMS.get(p, p) for p in platforms]

def _always_mingw(_settings, platforms):
    return mingw_platforms(True, platforms)

def _mingw_executable_impl(ctx):
    executable = ctx.executable.actual
    out = ctx.actions.declare_file(ctx.label.name + "/" + executable.basename)
    ctx.actions.symlink(output = out, target_file = executable, is_executable = True)
    runfiles = ctx.runfiles([out]).merge(ctx.attr.actual[0][DefaultInfo].default_runfiles)
    return [DefaultInfo(executable = out, files = depset([out]), runfiles = runfiles)]

mingw_executable = rule(
    implementation = _mingw_executable_impl,
    doc = "An executable built with the MinGW ABI when the build is for a rules_dx Windows platform, for a tool whose sources do not compile with MSVC.",
    attrs = {
        "actual": attr.label(
            mandatory = True,
            executable = True,
            cfg = platforms_transition(platforms = lambda _attr, _current: [], retarget = _always_mingw),
        ),
    },
    executable = True,
)
