"""Validation of the Android platform attributes."""

load("//android/private/sdk:repos.bzl", "ANDROID_API_LEVEL")
load("//core/modules:platforms.bzl", "PLATFORMS")

visibility(["//android/private/library", "//android/private/toolchain", "//android/tests"])

TUPLE_PLATFORMS = {"device": "android_arm64", "emulator": "android_x86_64"}

TUPLES = {
    name: struct(
        constraints = [str(Label(constraint)) for constraint in PLATFORMS[platform]["constraints"]],
        cpu = PLATFORMS[platform]["cpu"],
        rust_triple = PLATFORMS[platform]["rust"],
    )
    for name, platform in TUPLE_PLATFORMS.items()
}

_CXX_RUNTIMES = ["shared", "static", "none"]

def android_tuples():
    """Returns the supported native tuple names."""
    return sorted(TUPLES.keys())

def android_tuple_errors(name, api_level):
    """Returns one error string per rejected tuple or API level selection."""
    if name not in TUPLES:
        return ["android: unknown tuple '" + name + "': want " + ", ".join(android_tuples())]
    if api_level != 0 and api_level < ANDROID_API_LEVEL:
        return ["android: api_level " + str(api_level) + " is below " + str(ANDROID_API_LEVEL)]
    return []

def android_cxx_runtime_errors(runtime):
    """Returns one error string when the C++ runtime choice is unknown."""
    if runtime in _CXX_RUNTIMES:
        return []
    return ["android: cxx_runtime '" + runtime + "' is unknown: want " + ", ".join(_CXX_RUNTIMES)]
