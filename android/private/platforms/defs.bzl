"""The default and the lowest Android API level."""

load("//core/modules:platforms.bzl", "MIN_OS_FLOOR", "MIN_OS_LOWEST")

visibility(["//android/private/packaging", "//android/private/toolchain"])

def api_floor():
    """Returns the Android API level of a target that sets none."""
    return int(MIN_OS_FLOOR["android"])

def api_lowest():
    """Returns the lowest supported Android API level."""
    return int(MIN_OS_LOWEST["android"])
