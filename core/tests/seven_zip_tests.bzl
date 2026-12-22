"""Shared 7-Zip extractor pin tests."""

load("//core:host.bzl", "host_cell_of")
load("//core:platform_key.bzl", "exe_name", "strip_exe")
load("//core:seven_zip.bzl", "decode_seven_zip", "seven_zip_extractors", "seven_zip_host_error", "seven_zip_reads_rpm")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

visibility("private")

_SHA256 = "0" * 64

_WINDOWS = {"archive": None, "binary": "7zr.exe", "sha256": _SHA256, "urls": ["https://example.com/7zr.exe", "https://mirror.example.com/7zr.exe"]}

_CELLS = {
    "linux_x86_64": {"archive": "7z-linux-x64.tar.xz", "binary": "7zzs", "sha256": _SHA256, "urls": ["https://example.com/7z-linux-x64.tar.xz"]},
    "windows_arm64": _WINDOWS,
    "windows_x86_64": _WINDOWS,
}

def _checks():
    extractors = seven_zip_extractors(_CELLS)
    return [
        expect_equal("pinned hosts", sorted(extractors.keys()), ["linux_x86_64", "windows_arm64", "windows_x86_64"]),
        expect_equal("archive extractor", extractors["linux_x86_64"], struct(archive = "7z-linux-x64.tar.xz", binary = "7zzs", sha256 = _SHA256, url = "https://example.com/7z-linux-x64.tar.xz")),
        expect_equal("single file extractor takes the first url", extractors["windows_x86_64"], struct(archive = None, binary = "7zr.exe", sha256 = _SHA256, url = "https://example.com/7zr.exe")),
        expect_equal("windows arm64 runs the x86 binary", extractors["windows_arm64"], extractors["windows_x86_64"]),
        expect_equal("a repository rule gets the extractors from their JSON", decode_seven_zip(json.encode(extractors)), extractors),
        expect_equal("a pinned host has no error", seven_zip_host_error(extractors, "Linux", "amd64"), ""),
        expect_equal(
            "an unpinned host names the pinned ones",
            seven_zip_host_error(extractors, "Mac OS X", "x86_64"),
            "the pinned 7-Zip extractor runs on linux_x86_64, windows_arm64, windows_x86_64 hosts only, not Mac OS X x86_64",
        ),
        expect_equal("a tar archive extractor reads rpm", seven_zip_reads_rpm(extractors["linux_x86_64"]), True),
        expect_equal("the 7zr extractor does not read rpm", seven_zip_reads_rpm(extractors["windows_x86_64"]), False),
        expect_equal("hosts", [
            host_cell_of("Windows 11", "amd64"),
            host_cell_of("windows", "aarch64"),
            host_cell_of("mac os x", "aarch64"),
            host_cell_of("linux", "amd64"),
        ], ["windows_x86_64", "windows_arm64", "macos_arm64", "linux_x86_64"]),
        expect_equal("executable names", [exe_name("dx", True), exe_name("dx", False), strip_exe("7zr.exe"), strip_exe("7zzs"), strip_exe(".exe")], ["dx.exe", "dx", "7zr", "7zzs", ""]),
    ]

seven_zip_tests = load_tests(_checks)
