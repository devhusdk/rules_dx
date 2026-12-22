"""The Android API level floor and its default."""

load("//core/modules:platforms.bzl", "MIN_OS_FLOOR")

visibility(["//android/private/packaging", "//android/private/toolchain", "//android/tests"])

def api_floor():
    """Returns the minimum supported Android API level."""
    return int(MIN_OS_FLOOR["android"])

def min_os_level(min_os):
    """Returns the Android API level a min_os dict sets, with zero meaning the floor."""
    level = int(min_os.get("android", "0"))
    return level if level != api_floor() else 0
