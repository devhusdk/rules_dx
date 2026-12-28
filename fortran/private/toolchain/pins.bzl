"""Pinned Flang compiler, and flang-rt source identities; the archive data is in pins.json."""

load("@dx_pins_data//:dx_fortran.bzl", "DATA")
load("//core/private:platform_constraints.bzl", "cell_constraints")

visibility(["//core/tests", "//fortran/private", "//fortran/tests", "//tools/prebuilt"])

_PINS = DATA

FLANG_VERSION = _PINS["version"]

FLANG_RT = _PINS["archives"]["flang_rt"]

FORTRAN_CELLS = {
    cell: struct(
        constraints = cell_constraints(cell),
        sha256 = pin["sha256"],
        urls = pin["urls"],
    )
    for cell, pin in _PINS["cells"].items()
}
