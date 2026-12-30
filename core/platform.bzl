"""Reads the operating system and cpu of a Bazel platform label for rules that record them."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@dx_platforms//:host.bzl", "HOST")
load("//core:platform_key.bzl", "target_has", "windows_os_attr")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "MIN_OS_FLOOR", "PLATFORMS")
load("//platforms/private:min_os.bzl", "min_os_below", "min_os_value")
load("//tools/platforms:defs.bzl", "HOST_PLATFORM", "moved_host_platform")

visibility(["//android/...", "//appimage/...", "//apple/...", "//cc/...", "//core/...", "//deploy/...", "//dotnet/tests", "//elixir/...", "//erlang/...", "//flutter/private/...", "//go/private/...", "//msix/...", "//ocaml/...", "//php/...", "//platforms/...", "//python/...", "//qt/...", "//rust/...", "//swift/...", "//tools/docs/ir", "//tools/docs/support_matrix/...", "//tools/testing/conformance/..."])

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
} | {
    name + "_" + libc: Label("//tools/platforms:" + name + "_" + libc)
    for name in HOST_PLATFORMS
    for libc in PLATFORMS[name]["libc"]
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

def _as_is(_settings, _platforms):
    return None

def platforms_transition(implementation = _no_settings, inputs = [], outputs = [], platforms = _attr_platforms, single = "", retarget = _as_is):
    """Returns a transition that builds once per platform that platforms(attr, current) returns, or for current when it returns []. retarget(settings, platforms) may replace each of those, or returns None to keep it."""

    def _target(settings, chosen):
        return retarget(settings, [str(p) for p in chosen]) or chosen

    def _impl(settings, attr):
        chosen = platforms(attr, settings[_PLATFORMS])
        if not chosen:
            return _with_platforms(implementation(settings, attr, []), _target(settings, settings[_PLATFORMS]))
        if single:
            error = single_platform_error(single, chosen)
            if error:
                fail(error)
        if len(chosen) == 1:
            return _with_platforms(implementation(settings, attr, chosen), _target(settings, chosen))
        return {p: _with_platforms(implementation(settings, attr, [p]), _target(settings, [p])) for p in chosen}

    return transition(
        implementation = _impl,
        inputs = [_PLATFORMS] + [s for s in inputs if s != _PLATFORMS],
        outputs = [_PLATFORMS] + [s for s in outputs if s != _PLATFORMS],
    )

PLATFORMS_ATTRS = {
    "min_os": attr.string_dict(
        doc = "Oldest version of each OS the target runs on, such as {\"ios\": \"18.0\"}. An OS it leaves out keeps the version of the build.",
    ),
    "platforms": attr.string_list(
        doc = "Platforms the target builds for, set by the macro. Empty uses the current target platform.",
    ),
    "platforms_move_to": attr.string(
        doc = "Label of the platform the target moves to, set by the macro. Empty when it already builds for one of platforms.",
    ),
}

LIBRARY_MIN_OS_SUFFIX = "_min_os"

_LIBRARY_TOO_OLD_BUILD = Label("//platforms:library_too_old_build")

LIBRARY_PLATFORMS_ATTRS = PLATFORMS_ATTRS | {
    "sets_min_os": attr.bool(
        doc = "Whether the library builds for its min_os on every platform, set by the macro. Otherwise it only checks min_os when it stays on the platform of its consumer.",
    ),
    "_library_too_old_build": attr.label(default = _LIBRARY_TOO_OLD_BUILD, providers = [BuildSettingInfo]),
}

_MIN_OS_SETTINGS = {
    "android": str(Label("//platforms:android_api_level")),
    "ios": "//command_line_option:ios_minimum_os",
    "macos": "//command_line_option:macos_minimum_os",
}

def moved_platform(attr, current):
    """Returns the platform a wrapper holding PLATFORMS_ATTRS moves to, or [] when it stays."""
    target = getattr(attr, "platforms_move_to", "")
    if not target or any([str(platform) in attr.platforms for platform in current]):
        return []
    return [target]

# Why: names the iOS constraint to select on and restricts no target.
_IOS = Label("@platforms//os:ios")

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

def platform_os(platforms):
    """Returns the OS of the first platform, or "" when rules_dx has no name for it."""
    text = str(platforms[0]).partition("//")[2] if platforms else ""
    for prefix, name in PLATFORM_LABEL_PREFIXES.items():
        if text.startswith(prefix):
            return PLATFORMS[name]["os"]
    return ""

def min_os_settings(settings, min_os, current_os, target_os):
    """Returns the minimum OS settings of a target for target_os below one for current_os; "" is an OS rules_dx does not know. Without min_os they keep their values, except that iOS gets its floor, since Bazel reads an unset one as the SDK version, and leaving iOS unsets it."""
    out = {setting: settings[setting] for setting in _MIN_OS_SETTINGS.values()}
    ios = _MIN_OS_SETTINGS["ios"]
    if target_os == "ios" and out[ios] == None:
        out[ios] = MIN_OS_FLOOR["ios"]
    elif current_os == "ios" and target_os not in ["", "ios"]:
        out[ios] = None
    for os, version in min_os.items():
        if target_os in ["", os]:
            out[_MIN_OS_SETTINGS[os]] = min_os_value(os, version)
    return out

def library_too_old_build(settings, min_os, target_os):
    """Returns the OS and version that settings build a library for when its min_os is newer, or ""."""
    if target_os not in min_os:
        return ""
    current = str(settings[_MIN_OS_SETTINGS[target_os]] or MIN_OS_FLOOR[target_os])
    return target_os + " " + current if min_os_below(target_os, current, min_os[target_os]) else ""

def check_library_min_os(ctx):
    """Fails when a library holding LIBRARY_PLATFORMS_ATTRS is built for an older OS than its min_os."""
    too_old = ctx.attr._library_too_old_build[BuildSettingInfo].value
    if not too_old:
        return
    os, _, current = too_old.partition(" ")
    fail("{label} needs {os} {want}, but this build is for {os} {current}. Set min_os = {{\"{os}\": \"{want}\"}} on the app, binary, test or library that uses it. A rule without min_os, such as cc_objc_library, takes the version of the target that uses it: set min_os there and tag the rule manual. To build only this library, build {label}{suffix}.".format(
        current = current,
        label = ctx.label,
        os = os,
        suffix = LIBRARY_MIN_OS_SUFFIX,
        want = ctx.attr.min_os[os],
    ))

def _current_os(settings):
    """Returns the OS that settings, holding HOST_BUILD_SETTINGS, build for, or "" when rules_dx has no name for it."""
    current = platform_os(settings[_PLATFORMS])
    if not current and HOST in PLATFORMS and host_build(settings):
        return PLATFORMS[HOST]["os"]
    return current

def checks_build_for_ios(host_os, current_os, owner_compatible_with):
    """Whether a check builds its target for the iOS simulator: only on a Mac, which has the iOS SDK, in a build for macOS, which would leave an iOS-only target out."""
    return host_os == "macos" and current_os == "macos" and _IOS in owner_compatible_with

_CHECK_SETTINGS = [_PLATFORMS] + _MIN_OS_SETTINGS.values()

def _check_platform_impl(settings, attr):
    host_os = PLATFORMS[HOST]["os"] if HOST in PLATFORMS else ""
    current_os = _current_os(settings)
    if not checks_build_for_ios(host_os, current_os, attr.owner_compatible_with):
        return {setting: settings[setting] for setting in _CHECK_SETTINGS}
    return _with_platforms(min_os_settings(settings, {}, current_os, "ios"), [str(PLATFORM_LABELS["ios_sim_arm64"])])

check_platform_transition = transition(
    implementation = _check_platform_impl,
    inputs = _CHECK_SETTINGS + [_HOST_PLATFORM],
    outputs = _CHECK_SETTINGS,
)

def moved_platform_transition(implementation = _no_settings, inputs = [], outputs = [], library = False, retarget = _as_is):
    """Returns the rule transition of a wrapper holding PLATFORMS_ATTRS: it moves the target to its platform, sets its min_os and applies implementation(settings, attr, platforms). A library, whose rule holds LIBRARY_PLATFORMS_ATTRS and calls check_library_min_os, keeps the version of its consumer unless it moves or sets_min_os. retarget is that of platforms_transition."""
    too_old_build = str(_LIBRARY_TOO_OLD_BUILD)
    if library:
        outputs = outputs + [too_old_build]

    def _impl(settings, attr, moved):
        current_os = _current_os(settings)
        target_os = platform_os(moved) if moved else current_os
        min_os = getattr(attr, "min_os", {})
        only_checks = library and not moved and not attr.sets_min_os
        out = implementation(settings, attr, moved) | min_os_settings(settings, {} if only_checks else min_os, current_os, target_os)
        if library:
            out[too_old_build] = library_too_old_build(out, min_os, target_os)
        return out

    return platforms_transition(
        _impl,
        inputs = inputs + [_HOST_PLATFORM] + _MIN_OS_SETTINGS.values(),
        outputs = outputs + _MIN_OS_SETTINGS.values(),
        platforms = _buildable_platform,
        retarget = retarget,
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
