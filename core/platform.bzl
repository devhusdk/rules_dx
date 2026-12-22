"""Reads the operating system and cpu of a Bazel platform label for rules that record them."""

load("//core:platform_key.bzl", "target_has", "windows_os_attr")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//tools/platforms:defs.bzl", "HOST_PLATFORM", "moved_host_platform")

visibility(["//android/...", "//appimage/...", "//apple/...", "//cc/...", "//core/...", "//deploy/...", "//dotnet/private/...", "//erlang/...", "//flutter/private/...", "//msix/...", "//ocaml/...", "//platforms/...", "//python/...", "//qt/...", "//rust/...", "//swift/...", "//tools/docs/support_matrix/...", "//tools/testing/conformance/..."])

package_relative_label = native.package_relative_label

DxProbePlatformInfo = provider(
    doc = "Operating system and cpu of the platform a probe was built for.",
    fields = {
        "cpu": "x86_64, aarch64, or empty when the cpu is not recognised.",
        "os": "linux, macos, windows, or empty when the os is not recognised.",
    },
)

PLATFORM_LABELS = {name: moved_host_platform(name) for name in HOST_PLATFORMS} | {
    "android_arm64": Label("//android:arm64-v8a"),
    "android_x86_64": Label("//android:x86_64"),
    "ios_arm64": Label("@apple_support//platforms:ios_arm64"),
    "ios_sim_arm64": Label("@apple_support//platforms:ios_sim_arm64"),
    "ios_sim_x86_64": Label("@apple_support//platforms:ios_x86_64"),
    "wasip1_wasm32": Label("@rules_rust//rust/platform:wasip1"),
    "web_wasm32": Label("@rules_rust//rust/platform:wasm32"),
}

PLATFORM_LABEL_PREFIXES = {
    str(Label("//tools/platforms:" + name) if name in HOST_PLATFORMS else label).partition("//")[2]: name
    for name, label in PLATFORM_LABELS.items()
}

def platform_error(entry):
    """Returns why a platforms entry is neither a platform name nor a label, or ""."""
    if type(entry) == "Label" or entry in PLATFORM_LABELS or ":" in entry or "/" in entry:
        return ""
    return "unknown platform {}: use one of {}, or the label of your own platform".format(entry, ", ".join(sorted(PLATFORM_LABELS)))

def platform_labels(platforms):
    """Returns the Labels a macro's platforms list names; relative labels resolve in the calling package."""
    for entry in platforms:
        error = platform_error(entry)
        if error:
            fail(error)
    return [PLATFORM_LABELS.get(entry) or package_relative_label(entry) for entry in platforms]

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

PLATFORMS_ATTRS = {
    "platforms": attr.string_list(
        doc = "Platforms the target builds for, set by the macro. Empty uses the current target platform.",
    ),
    "platforms_move_to": attr.string(
        doc = "Label of the platform the target moves to, set by the macro. Empty when it already builds for one of platforms.",
    ),
}

def moved_platform(attr, current):
    """Returns the platform a wrapper holding PLATFORMS_ATTRS moves to, or [] when it stays."""
    target = getattr(attr, "platforms_move_to", "")
    if not target or any([str(platform) in attr.platforms for platform in current]):
        return []
    return [target]

_WASM_PLATFORMS = {str(PLATFORM_LABELS[name]): name for name in ["wasip1_wasm32", "web_wasm32"]}

def wasm_error(attr, moved):
    """Returns why a wrapper cannot build for the WebAssembly platform it moves to, or ""."""
    if not moved or moved[0] not in _WASM_PLATFORMS or getattr(attr, "_wasm", False):
        return ""
    return "{}: rules_dx has no WebAssembly toolchain for this rule, so it cannot build for {}; platforms/README.md lists what builds WebAssembly".format(attr.name, _WASM_PLATFORMS[moved[0]])

def _buildable_platform(attr, current):
    moved = moved_platform(attr, current)
    error = wasm_error(attr, moved)
    if error:
        fail(error)
    return moved

def moved_platform_transition(implementation = _no_settings, inputs = [], outputs = []):
    """Returns the rule transition of a wrapper holding PLATFORMS_ATTRS: it moves the target to its platform and applies implementation(settings, attr, platforms)."""
    return platforms_transition(implementation, inputs = inputs, outputs = outputs, platforms = _buildable_platform)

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

def single_platform_attrs(rule):
    """Returns the platforms attr and probe of a rule that builds for at most one platform."""
    return {
        "platforms": attr.string_list(
            doc = "Label of the one platform to build for. Empty uses the current target platform.",
        ),
        "_platform_probe": attr.label(
            cfg = platforms_transition(single = rule),
            default = Label("//core:platform_probe"),
        ),
    }

def platform_identity(ctx):
    """Returns the DxProbePlatformInfo for the one entry of ctx.attr.platforms, or for the current platform when empty."""
    return ctx.attr._platform_probe[0][DxProbePlatformInfo]

def single_platform_error(rule, platforms):
    """Returns the error for a platforms list that does not hold exactly one item, or ""."""
    if len(platforms) == 1:
        return ""
    return rule + ": platforms takes exactly one platform, got " + str(len(platforms))

def msvc_crt_static_flag(arg):
    """Whether a rustc argument turns on +crt-static."""
    return arg.startswith(("-Ctarget-feature=", "--codegen=target-feature=")) and "+crt-static" in arg
