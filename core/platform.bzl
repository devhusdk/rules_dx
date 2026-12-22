"""Reads the operating system and cpu of a Bazel platform label for rules that record them."""

load("//core:platform_key.bzl", "target_has", "windows_os_attr")
load("//tools/platforms:defs.bzl", "HOST_PLATFORM")

visibility(["//android/...", "//appimage/...", "//apple/...", "//cc/...", "//core/...", "//deploy/...", "//erlang/...", "//msix/...", "//python/...", "//qt/...", "//rust/...", "//swift/...", "//tools/testing/conformance/..."])

DxProbePlatformInfo = provider(
    doc = "Operating system and cpu of the platform a probe was built for.",
    fields = {
        "cpu": "x86_64, aarch64, or empty when the cpu is not recognised.",
        "os": "linux, macos, windows, or empty when the os is not recognised.",
    },
)

_PLATFORMS = "//command_line_option:platforms"

_HOST_PLATFORM = "//command_line_option:host_platform"

_HOST_PLATFORM_ALIASES = {
    str(Label("@bazel_tools//tools:host_platform")): str(Label("@platforms//host")),
    str(Label("//tools/platforms:host_platform")): str(HOST_PLATFORM),
}

HOST_BUILD_SETTINGS = [_PLATFORMS, _HOST_PLATFORM]

def host_build(settings):
    """Whether settings, holding HOST_BUILD_SETTINGS, build for --host_platform, which Bazel fills an empty --platforms with after resolving aliases in --platforms only."""
    host = str(settings[_HOST_PLATFORM])
    platforms = [str(p) for p in settings[_PLATFORMS]]
    return not platforms or platforms == [_HOST_PLATFORM_ALIASES.get(host, host)]

def _attr_platforms(attr, _current):
    """Returns attr.platforms as strings, or [] when the rule has none."""
    return [str(p) for p in (getattr(attr, "platforms", None) or [])]

def _no_settings(_settings, _attr, _platforms):
    return {}

def _with_platforms(settings, platforms):
    out = dict(settings)
    out[_PLATFORMS] = platforms
    return out

def platforms_transition(implementation = _no_settings, inputs = [], outputs = [], platforms = _attr_platforms, single = ""):
    """Returns a transition that builds once per platform that platforms(attr, current) returns, or for current when it returns []."""

    def _impl(settings, attr):
        chosen = platforms(attr, settings[_PLATFORMS])
        if not chosen:
            return _with_platforms(implementation(settings, attr, []), settings[_PLATFORMS])
        if single:
            error = single_platform_error(single, chosen)
            if error:
                fail(error)
        if len(chosen) == 1:
            return _with_platforms(implementation(settings, attr, chosen), chosen)
        return {p: _with_platforms(implementation(settings, attr, [p]), [p]) for p in chosen}

    return transition(
        implementation = _impl,
        inputs = [_PLATFORMS] + [s for s in inputs if s != _PLATFORMS],
        outputs = [_PLATFORMS] + [s for s in outputs if s != _PLATFORMS],
    )

platform_transition = platforms_transition(platforms = lambda attr, _current: [str(attr.platform)] if attr.platform else [])

def _platform_probe_impl(ctx):
    """Reports the os and cpu of the target platform."""
    os = ""
    for name in ["linux", "macos", "windows"]:
        if target_has(ctx, getattr(ctx.attr, "_os_" + name)):
            os = name
    cpu = ""
    for name, constraint in [("x86_64", ctx.attr._cpu_x86_64), ("aarch64", ctx.attr._cpu_arm64)]:
        if target_has(ctx, constraint):
            cpu = name
    return [DxProbePlatformInfo(os = os, cpu = cpu)]

platform_probe = rule(
    implementation = _platform_probe_impl,
    doc = "Reports the os and cpu of the target platform as DxProbePlatformInfo.",
    attrs = {
        "_cpu_arm64": attr.label(default = Label("@platforms//cpu:aarch64")),
        "_cpu_x86_64": attr.label(default = Label("@platforms//cpu:x86_64")),
        "_os_linux": attr.label(default = Label("@platforms//os:linux")),
        "_os_macos": attr.label(default = Label("@platforms//os:macos")),
        "_os_windows": windows_os_attr(),
    },
)

PLATFORM_ATTRS = {
    "platform": attr.label(
        doc = "Platform the recorded os and cpu describe. Defaults to the current target platform.",
        providers = [platform_common.PlatformInfo],
    ),
    "_platform_probe": attr.label(
        cfg = platform_transition,
        default = Label("//core:platform_probe"),
    ),
}

def single_platform_attrs(rule):
    """Returns the platforms attr and probe of a rule that builds for at most one platform."""
    return {
        "platforms": attr.string_list(
            doc = "The one platform label to build for. Empty uses the current target platform.",
        ),
        "_platform_probe": attr.label(
            cfg = platforms_transition(single = rule),
            default = Label("//core:platform_probe"),
        ),
    }

def platform_identity(ctx):
    """Returns the DxProbePlatformInfo for ctx.attr.platform, or for the current platform when unset."""
    return ctx.attr._platform_probe[0][DxProbePlatformInfo]

def single_platform_error(rule, platforms):
    """Returns the error for a platforms list that does not hold exactly one item, or ""."""
    if len(platforms) == 1:
        return ""
    return rule + ": platforms takes exactly one platform label, got " + str(len(platforms))

def msvc_crt_static_flag(arg):
    """Whether a rustc argument turns on +crt-static."""
    return arg.startswith(("-Ctarget-feature=", "--codegen=target-feature=")) and "+crt-static" in arg
