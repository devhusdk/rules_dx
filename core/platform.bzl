"""Reads the operating system and cpu of a Bazel platform label for rules that record them."""

load("//core:platform_key.bzl", "windows_os_attr")

visibility(["//android/...", "//appimage/...", "//apple/...", "//cc/...", "//core/...", "//deploy/...", "//erlang/...", "//msix/...", "//qt/...", "//rust/...", "//swift/..."])

DxProbePlatformInfo = provider(
    doc = "Operating system and cpu of the platform a probe was built for.",
    fields = {
        "cpu": "x86_64, aarch64, or empty when the cpu is not recognised.",
        "os": "linux, macos, windows, or empty when the os is not recognised.",
    },
)

_PLATFORMS = "//command_line_option:platforms"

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
        if ctx.target_platform_has_constraint(getattr(ctx.attr, "_os_" + name)[platform_common.ConstraintValueInfo]):
            os = name
    cpu = ""
    for name, constraint in [("x86_64", ctx.attr._cpu_x86_64), ("aarch64", ctx.attr._cpu_arm64)]:
        if ctx.target_platform_has_constraint(constraint[platform_common.ConstraintValueInfo]):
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

def prepend_toolchains(first, current):
    """Returns first followed by each toolchain of current that first does not already hold."""
    toolchains = [str(t) for t in first]
    for t in current:
        if str(t) not in toolchains:
            toolchains.append(str(t))
    return toolchains

def msvc_crt_static_flag(arg):
    """Whether a rustc argument turns on +crt-static."""
    return arg.startswith(("-Ctarget-feature=", "--codegen=target-feature=")) and "+crt-static" in arg
