"""Pinned Flang compiler, and flang-rt source identities; the archive data is in pins.json."""

load("//core/private:platform_constraints.bzl", "cell_constraints")
load("//core/private/pins:dx_fortran.bzl", "DATA")

_PINS = DATA

FLANG_VERSION = _PINS["version"]

FLANG_RT = _PINS["archives"]["flang_rt"]

FORTRAN_CELLS = {
    cell: struct(
        constraints = cell_constraints(cell),
        sha256 = pin["sha256"],
        strip_prefix = pin["strip_prefix"],
        urls = pin["urls"],
    )
    for cell, pin in _PINS["cells"].items()
}
