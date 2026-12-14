"""Execution platforms and toolchains Swift targets build with."""

load("//core:platform.bzl", "prepend_toolchains")

_EXEC = "//command_line_option:extra_execution_platforms"
_TOOLCHAINS = "//command_line_option:extra_toolchains"
_EXEC_HOST = str(Label("//swift/private/platforms:exec_host"))
_EXEC_LINUX = [str(Label("//swift/private/platforms:exec_linux_" + cpu)) for cpu in ["aarch64", "x86_64"]]

def swift_platform_settings(settings, attr, platforms):
    """Returns the execution platforms and toolchains for Swift: the host, then the requested platform or every Linux cpu."""
    toolchains = prepend_toolchains(attr._swift_extra_toolchains, settings[_TOOLCHAINS])
    if len(platforms) == 0:
        return {_EXEC: settings[_EXEC], _TOOLCHAINS: toolchains}
    requested = str(platforms[0])
    first = [_EXEC_HOST] + (_EXEC_LINUX if requested in _EXEC_LINUX else [p for p in [requested] if p != _EXEC_HOST])
    return {
        _EXEC: first + [str(p) for p in settings[_EXEC] if str(p) not in first],
        _TOOLCHAINS: toolchains,
    }

SWIFT_PLATFORM_SETTINGS = [_EXEC, _TOOLCHAINS]

def swift_linux_platforms():
    """Returns the Linux platform for the current target cpu, or no platform elsewhere."""
    return select({
        Label("//swift/private/platforms:is_linux_aarch64"): [str(Label("//swift/private/platforms:exec_linux_aarch64"))],
        Label("//swift/private/platforms:is_linux_x86_64"): [str(Label("//swift/private/platforms:exec_linux_x86_64"))],
        "//conditions:default": [],
    })
