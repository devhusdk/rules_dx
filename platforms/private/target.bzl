"""The transition that moves a target to its platform."""

load("@dx_platforms//:host.bzl", "HOST")
load(":names.bzl", "PLATFORMS", "full_name", "matches", "platforms_error")

visibility(["//platforms/..."])

_PLATFORMS = "//command_line_option:platforms"
_CURRENT = str(Label("//platforms:current"))

MIN_OS_FLAGS = {
    "android": str(Label("//platforms:min_os_android")),
    "ios": "//command_line_option:ios_minimum_os",
    "macos": "//command_line_option:macos_minimum_os",
    "windows": str(Label("//platforms:min_os_windows")),
}

def current_name(current):
    """Returns the platform name a build is for, with the empty flag meaning the host."""
    return current or HOST

def move_to(platforms, current):
    """Returns the platform name a target with this platforms list moves to, or "" when it stays."""
    if not platforms:
        return ""
    name = current_name(current)
    for entry in platforms:
        if name and matches(entry, name):
            return ""
    return full_name(platforms[0], platforms)

def current_error(current):
    """Returns why a current flag value is not a platform name, or "" when it is one or empty."""
    if not current or current in PLATFORMS:
        return ""
    return "--@rules_dx//platforms:current={} is not a platform name: use one of {}".format(current, ", ".join(sorted(PLATFORMS)))

def min_os_error(min_os):
    """Returns why a min_os dict is invalid, or "" when it is valid."""
    for os in min_os:
        if os not in MIN_OS_FLAGS:
            return "min_os: unknown OS {}: use one of {}".format(os, ", ".join(sorted(MIN_OS_FLAGS)))
    return ""

def transition_error(current, platforms, min_os):
    """Returns why platform_transition cannot move a target, or "" when it can."""

    return current_error(current) or platforms_error(platforms, False) or min_os_error(min_os)

def _transition_impl(settings, attr):
    out = {key: settings[key] for key in [_PLATFORMS, _CURRENT] + MIN_OS_FLAGS.values()}
    platforms = getattr(attr, "platforms", None) or []
    min_os = getattr(attr, "min_os", None) or {}
    error = transition_error(settings[_CURRENT], platforms, min_os)
    if error:
        fail(error)
    for os, version in min_os.items():
        out[MIN_OS_FLAGS[os]] = version
    target = move_to(platforms, settings[_CURRENT])
    if target:
        out[_PLATFORMS] = [str(Label("//platforms:" + target))]
        out[_CURRENT] = target
    return out

platform_transition = transition(
    implementation = _transition_impl,
    inputs = [_PLATFORMS, _CURRENT] + MIN_OS_FLAGS.values(),
    outputs = [_PLATFORMS, _CURRENT] + MIN_OS_FLAGS.values(),
)
