"""The platforms the Swift wrappers build for, from swift/lang.json plus iOS."""

load("//core:platform_support.bzl", "compatible_with", "lang_platforms", "platform_support")
load("//core/platforms:limits.bzl", "limit_by_os")

visibility(["//swift/private"])

_CPUS = {"arm64": "aarch64", "x86_64": "x86_64"}

SWIFT_PLATFORMS = {id: (os, _CPUS[cpu]) for id, (os, cpu) in lang_platforms("swift").items()}

PLATFORM_SUPPORT = platform_support(
    [Label("@platforms//os:ios")] + [
        Label("//swift/private/platforms:is_{}_{}".format(os, cpu))
        for os, cpu in sorted(SWIFT_PLATFORMS.values())
    ],
    "swift",
)

SWIFT_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

SWIFT_FUZZ_COMPATIBLE_WITH = limit_by_os("swift_fuzz")
