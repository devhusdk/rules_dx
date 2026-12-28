"""Pinned AppImage runtimes; the archive data is in pins.json."""

load("@dx_pins_data//:dx_appimage.bzl", "DATA")

visibility(["//appimage/tests"])

_ARCHIVES = DATA["archives"]

RUNTIME_VERSION = _ARCHIVES["runtime_x86_64"]["version"]

RUNTIMES = {arch: _ARCHIVES["runtime_" + arch] for arch in ["aarch64", "x86_64"]}
