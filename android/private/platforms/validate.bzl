"""Validation of the Android platform attributes."""

load("//core/modules:platforms.bzl", "PLATFORMS")

visibility(["//android/private/toolchain", "//android/tests"])

_TUPLE_PLATFORMS = {"device": "android_arm64", "emulator": "android_x86_64"}

TUPLES = {
    name: struct(
        constraints = [str(Label(constraint)) for constraint in PLATFORMS[platform]["constraints"]],
        cpu = PLATFORMS[platform]["cpu"],
        rust_triple = PLATFORMS[platform]["rust"],
    )
    for name, platform in _TUPLE_PLATFORMS.items()
}

_CXX_RUNTIMES = ["shared", "static", "none"]

def android_cxx_runtime_errors(runtime):
    """Returns one error string when the C++ runtime choice is unknown."""
    if runtime in _CXX_RUNTIMES:
        return []
    return ["android: cxx_runtime '" + runtime + "' is unknown: want " + ", ".join(_CXX_RUNTIMES)]
