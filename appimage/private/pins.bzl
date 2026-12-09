"""Pinned AppImage tool and runtime identities; the archive data is in pins.json."""

load("//core/private/pins:dx_appimage.bzl", "DATA")

_ARCHIVES = DATA["archives"]

ARCHES = ["aarch64", "x86_64"]

TOOL_VERSION = _ARCHIVES["appimagetool_x86_64"]["version"]

TOOLS = {
    arch: {"sha256": _ARCHIVES["appimagetool_" + arch]["sha256"], "url": _ARCHIVES["appimagetool_" + arch]["urls"][0]}
    for arch in ARCHES
}

RUNTIME_VERSION = _ARCHIVES["runtime_x86_64"]["version"]

RUNTIMES = {
    arch: {"sha256": _ARCHIVES["runtime_" + arch]["sha256"], "url": _ARCHIVES["runtime_" + arch]["urls"][0]}
    for arch in ARCHES
}

MKSQUASHFS_VERSION = "4.6.1"

TOOL_BINARIES = ["appimagetool", "desktop-file-validate", "mksquashfs"]

SUPPORTED_CELLS = ["linux_arm64", "linux_x86_64"]
