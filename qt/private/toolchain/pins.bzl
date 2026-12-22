"""Pinned Qt cells, runtime closure and license identities."""

load("//core/pins:dx_qt.bzl", "DATA")
load(":layout_linux.bzl", LINUX_LAYOUT = "LAYOUT")
load(":linux_arm64.bzl", LINUX_ARM64 = "CELL", LINUX_ARM64_IDENTITY = "IDENTITY")
load(":linux_x86_64.bzl", LINUX_X86_64 = "CELL", LINUX_X86_64_IDENTITY = "IDENTITY")
load(":macos_arm64.bzl", MACOS_ARM64 = "CELL", MACOS_ARM64_IDENTITY = "IDENTITY")
load(":windows_arm64.bzl", WINDOWS_ARM64 = "CELL", WINDOWS_ARM64_IDENTITY = "IDENTITY")
load(":windows_x86_64.bzl", WINDOWS_X86_64 = "CELL", WINDOWS_X86_64_IDENTITY = "IDENTITY")

visibility(["//core/quality", "//core/tests", "//deploy/private", "//deploy/private/qt", "//qt/private", "//qt/private/platforms", "//qt/tests"])

_PINS = DATA

RUNTIME_REPOSITORIES = ["AppStream", "BaseOS"]

CLOSURES = ["core", "display", "gui"]

QT_LIBRARY_LICENSE = "LicenseRef-Qt-Commercial OR LGPL-3.0-only OR GPL-2.0-only OR GPL-3.0-only"

QT_TOOL_LICENSE = "LicenseRef-Qt-Commercial OR GPL-3.0-only WITH Qt-GPL-exception-1.0"

RUNTIME_PLUGINS = LINUX_LAYOUT.runtime_plugins

CELLS = {
    "linux_arm64": LINUX_ARM64,
    "linux_x86_64": LINUX_X86_64,
    "macos_arm64": MACOS_ARM64,
    "windows_arm64": WINDOWS_ARM64,
    "windows_x86_64": WINDOWS_X86_64,
}

IDENTITIES = {
    "linux_arm64": LINUX_ARM64_IDENTITY,
    "linux_x86_64": LINUX_X86_64_IDENTITY,
    "macos_arm64": MACOS_ARM64_IDENTITY,
    "windows_arm64": WINDOWS_ARM64_IDENTITY,
    "windows_x86_64": WINDOWS_X86_64_IDENTITY,
}

QT_LICENSE_TEXTS = {
    key: struct(sha256 = entry["sha256"], url = entry["urls"][0])
    for key, entry in _PINS["archives"].items()
    if not key.startswith("dejavu/")
}
