"""Execution platforms Swift targets build with."""

visibility(["//swift/private", "//swift/tests"])

_EXEC = "//command_line_option:extra_execution_platforms"
_EXEC_HOST = str(Label("//swift/private/platforms:exec_host"))
_EXEC_LINUX = [str(Label("//swift/private/platforms:exec_linux_" + cpu)) for cpu in ["aarch64", "x86_64"]]
_SWIFT_LINUX = [str(Label("//tools/platforms:swift_linux_" + cpu)) for cpu in ["aarch64", "x86_64"]]

def swift_platform_settings(settings, _attr, platforms):
    """Returns the execution platforms for Swift: the host, then the requested platform or every Linux cpu."""
    if len(platforms) == 0:
        return {_EXEC: settings[_EXEC]}
    requested = str(platforms[0])
    first = [_EXEC_HOST] + (_EXEC_LINUX if requested in _EXEC_LINUX + _SWIFT_LINUX else [p for p in [requested] if p != _EXEC_HOST])
    return {_EXEC: first + [str(p) for p in settings[_EXEC] if str(p) not in first]}

SWIFT_PLATFORM_SETTINGS = [_EXEC]

def swift_linux_platforms():
    """Returns the Linux platform for the current target cpu, or no platform elsewhere."""
    return select({
        Label("//swift/private/platforms:is_linux_aarch64"): [_SWIFT_LINUX[0]],
        Label("//swift/private/platforms:is_linux_x86_64"): [_SWIFT_LINUX[1]],
        "//conditions:default": [],
    })
