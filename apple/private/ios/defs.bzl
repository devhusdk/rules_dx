"""The iOS cells apps and frameworks build for."""

load("//apple/private/bundle:defs.bzl", "CC_COMPILER", "XCODE_CC")
load("//apple/private/provisioning:defs.bzl", _deployment_floor = "deployment_floor")
load("//core:platform.bzl", "platforms_transition")
load(":validate.bzl", "IOS_PLATFORMS", "IOS_PLATFORM_NAMES", "ios_sdk_for")

visibility(["//apple/tests"])

_PLATFORMS = IOS_PLATFORMS

_PLATFORM_TYPE_SETTING = "//command_line_option:apple_platform_type"

_MINIMUM_OS_SETTING = "//command_line_option:ios_minimum_os"

_XCODE_SETTING = "//command_line_option:xcode_version"

CELL_SETTINGS = [
    _PLATFORM_TYPE_SETTING,
    _MINIMUM_OS_SETTING,
    _XCODE_SETTING,
    CC_COMPILER,
]

def ios_platforms():
    """Returns the supported iOS platform names, such as device/arm64."""
    return sorted(_PLATFORMS.keys())

def platform_slice(platform):
    """Returns the environment/arch name of an iOS platform Label, or an empty string."""
    for key, label in _PLATFORMS.items():
        if label == platform:
            return key
    return ""

def ios_slice(platform):
    """Returns the environment/arch name of a resolved platform Label, or an empty string."""
    if platform == None:
        return ""
    return platform_slice(platform)

def split_platform(slice):
    """Returns the environment and arch of an environment/arch name, or empty strings."""
    if slice not in _PLATFORMS:
        return ("", "")
    parts = slice.split("/")
    return (parts[0], parts[1])

def platform_slices(labels):
    """Returns the environment/arch name of each platform Label, or the label text off iOS."""
    return [ios_slice(label) or str(label) for label in labels]

def single_cell(slices):
    """Returns the environment and arch of a one-entry slice list, or empty strings."""
    return split_platform(slices[0]) if len(slices) == 1 else ("", "")

def ios_platform_errors(kind, slices):
    """Returns one error string unless slices names exactly one supported iOS platform."""
    if len(slices) != 1:
        return ["{}: platforms takes exactly one iOS platform, got {}".format(kind, len(slices))]
    if slices[0] in _PLATFORMS:
        return []
    return [kind + ": platforms takes one of " + ", ".join(IOS_PLATFORM_NAMES.values())]

def _label(value):
    return value if type(value) == "Label" else Label(value)

def platform_for(environment, arch):
    """Returns the apple_support platform Label for one cell, or None."""
    return _PLATFORMS.get(environment + "/" + arch)

def cell_platforms(environment, arch, current):
    """Returns the platforms one cell builds for, or [] to keep current, an iOS platform or an invalid cell."""
    platform = platform_for(environment, arch)
    if platform == None:
        return []
    if len(current) > 0 and _label(current[0]) in _PLATFORMS.values():
        return []
    return [str(platform)]

def cell_settings(settings, environment, arch, deployment, xcode, platforms):
    """Returns the build settings beside the platforms that build one cell, unchanged on an iOS platform."""
    unchanged = {key: settings[key] for key in CELL_SETTINGS}
    if platform_for(environment, arch) == None:
        return unchanged
    changed = unchanged | XCODE_CC
    if not platforms:
        return changed
    changed[_PLATFORM_TYPE_SETTING] = "ios"
    changed[_MINIMUM_OS_SETTING] = deployment if deployment != "" else _deployment_floor(ios_sdk_for(environment))
    if xcode != "":
        changed[_XCODE_SETTING] = xcode
    return changed

ios_cell_transition = platforms_transition(
    implementation = lambda settings, attr, platforms: cell_settings(settings, attr.environment, attr.arch, attr.deployment, attr.xcode_version, platforms),
    inputs = CELL_SETTINGS,
    outputs = CELL_SETTINGS,
    platforms = lambda attr, current: cell_platforms(attr.environment, attr.arch, current),
)
