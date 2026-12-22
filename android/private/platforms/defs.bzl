"""The Android API level floor and its default."""

load("//android/private/sdk:repos.bzl", "ANDROID_API_LEVEL")

visibility(["//android/private/library", "//android/private/packaging", "//android/private/toolchain", "//android/tests"])

def api_floor():
    """Returns the minimum supported Android API level."""
    return ANDROID_API_LEVEL

def effective_api_level(api_level):
    """Returns the requested API level with zero meaning the floor."""
    return api_level if api_level != 0 else ANDROID_API_LEVEL

def min_os_level(min_os):
    """Returns the Android API level a min_os dict sets, with zero meaning the floor."""
    level = int(min_os.get("android", "0"))
    return level if level != ANDROID_API_LEVEL else 0
