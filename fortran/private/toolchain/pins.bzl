"""Pinned Flang compiler, and flang-rt source identities; the archive data is in pins.json."""

load("//core:platform_key.bzl", "platform_constraints")
load("//core/private/pins:dx_fortran.bzl", "DATA")

_PINS = DATA

FLANG_VERSION = _PINS["version"]

FLANG_RT_URLS = _PINS["archives"]["flang_rt"]["urls"]

FLANG_RT_SHA256 = _PINS["archives"]["flang_rt"]["sha256"]

FLANG_RT_PREFIX = _PINS["archives"]["flang_rt"]["strip_prefix"]

_CONSTRAINTS = {
    "linux_arm64": platform_constraints("linux_arm64"),
    "linux_x86_64": platform_constraints("linux_x86_64"),
    "macos_arm64": platform_constraints("macos_arm64"),
}

FORTRAN_CELLS = {
    cell: struct(
        constraints = _CONSTRAINTS[cell],
        sha256 = pin["sha256"],
        strip_prefix = pin["strip_prefix"],
        urls = pin["urls"],
    )
    for cell, pin in _PINS["cells"].items()
}
