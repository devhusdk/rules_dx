"""Tests for the GCC release each GCC repository unpacks."""

load("//cc/private/toolchain:gcc_releases.bzl", "gcc_releases")
load("//core/testing:defs.bzl", "expect_equal", "expect_true", "starlark_test")

visibility("private")

def _tag(platform, exec_platform = ""):
    return struct(
        exec_platform = exec_platform,
        glibc = "2.31",
        platform = platform,
        sha256 = "00",
        url = "https://example.com/gcc.tar.xz",
        version = "1.2.3",
    )

_CASES = {
    "no tag": ([], []),
    "a cross compiler": ([_tag("linux_arm64", "linux_x86_64")], ["dx_gcc_linux_aarch64_cross"]),
    "a native compiler": ([_tag("linux_x86_64")], ["dx_gcc_linux_x86_64"]),
    "both arm64 compilers": (
        [_tag("linux_arm64"), _tag("linux_x86_64", "linux_arm64")],
        ["dx_gcc_linux_aarch64", "dx_gcc_linux_x86_64_cross"],
    ),
}

def _replaced(tags):
    pinned = gcc_releases([])
    return sorted([name for name, release in gcc_releases(tags).items() if release != pinned[name]])

def gcc_releases_tests(name, size):
    release = gcc_releases([_tag("linux_x86_64")])["dx_gcc_linux_x86_64"]
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = [
            expect_equal(case + " replaces its own repositories only", _replaced(tags), replaced)
            for case, (tags, replaced) in _CASES.items()
        ] + [
            expect_equal("the tag names the archive", release.pin, {"sha256": "00", "url": "https://example.com/gcc.tar.xz"}),
            expect_equal("the tag names the versions", (release.version, release.glibc), ("1.2.3", "glibc_2.31")),
            expect_true("no file of your own archive is deleted", not release.unused_files),
        ],
    )
