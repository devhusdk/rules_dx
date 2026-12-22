"""The platforms the Swift wrappers build for, from swift/lang.json plus iOS."""

load("//core:platform_key.bzl", "platform_constraints")
load("//core:platform_support.bzl", "compatible_with", "lang_platforms", "platform_support")

visibility(["//swift/private"])

_CPUS = {"arm64": "aarch64", "x86_64": "x86_64"}

SWIFT_PLATFORMS = {id: (os, _CPUS[cpu]) for id, (os, cpu) in lang_platforms("swift").items()}

PLATFORM_SUPPORT = platform_support(
    "//swift/private:defs.bzl",
    "SWIFT_COMPATIBLE_WITH",
    [["@platforms//os:ios"]] + [
        platform_constraints(id)
        for id in sorted(SWIFT_PLATFORMS)
    ],
    [Label("@platforms//os:ios")] + [
        Label("//swift/private/platforms:is_{}_{}".format(os, cpu))
        for os, cpu in sorted(SWIFT_PLATFORMS.values())
    ],
    "swift",
)

SWIFT_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

SWIFT_FUZZ_COMPATIBLE_WITH = ["@platforms//os:linux"]
