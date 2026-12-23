"""The Android API level floor."""

load("//core/modules:platforms.bzl", "MIN_OS_FLOOR")

visibility(["//android/private/packaging", "//android/private/toolchain"])

def api_floor():
    """Returns the minimum supported Android API level."""
    return int(MIN_OS_FLOOR["android"])
