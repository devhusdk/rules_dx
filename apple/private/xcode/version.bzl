"""The Xcode version the Apple rules build with, and the transition that selects it."""

load("@dx_apple_xcode//:version.bzl", _XCODE_VERSION = "XCODE_VERSION")

visibility(["//apple/private/...", "//apple/tests", "//flutter/private"])

XCODE_VERSION = _XCODE_VERSION

_XCODE_SETTING = "//command_line_option:xcode_version"

def _xcode_impl(_settings, _attr):
    return {_XCODE_SETTING: XCODE_VERSION}

xcode_transition = transition(
    implementation = _xcode_impl,
    inputs = [],
    outputs = [_XCODE_SETTING],
)

def version_matches(declared, resolved):
    """Returns whether a resolved version carries every declared component."""
    wanted = declared.split(".")
    actual = resolved.split(".")
    for index in range(len(wanted)):
        have = actual[index] if index < len(actual) else "0"
        if have.isdigit() and wanted[index].isdigit():
            if int(have) != int(wanted[index]):
                return False
        elif have != wanted[index]:
            return False
    return True
