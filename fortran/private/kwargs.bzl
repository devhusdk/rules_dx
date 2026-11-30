"""Default attributes for the Fortran macros."""

load("//core:platform_support.bzl", "cells_support", "compatible_with", "lang_cells")
load("//core:wrapper.bzl", "dx_language_kwargs", "dx_warnings_as_errors")
load("//fortran/private/toolchain:pins.bzl", "FORTRAN_CELLS")

PLATFORM_SUPPORT = cells_support("//fortran/private:defs.bzl", "FORTRAN_COMPATIBLE_WITH", FORTRAN_CELLS, lang_cells("fortran"), "//fortran/private/toolchain", "constraints", unsupported = "fortran")

FORTRAN_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

SKIP_TAGS = []

LIBRARY_ATTRS = ["copts", "defines", "deps", "hdrs", "includes", "srcs"]

SHARED_ATTRS = ["tags", "target_compatible_with", "testonly"]

STRICT_COPTS = ["-fimplicit-none", "-fimplicit-none-ext", "-std=f2018", "-Werror"]

def fortran_strict_copts(kwargs):
    """Returns kwargs without warnings_as_errors and with the strict copts ahead of the user's copts, so a user flag overrides one."""
    out, strict = dx_warnings_as_errors(kwargs, STRICT_COPTS)
    out["copts"] = strict + (out.get("copts") or [])
    return out

def fortran_with_defaults(kwargs):
    """Returns kwargs with the strict copts, the qualified Fortran cell in target_compatible_with and the quality skip tags."""
    out = dx_language_kwargs(fortran_strict_copts(kwargs), SKIP_TAGS, FORTRAN_COMPATIBLE_WITH)
    out["copts"] = (out.get("copts") or []) + select({
        Label("//fortran:kcov_build"): ["-g"],
        "//conditions:default": [],
    })
    return out

def fortran_library_kwargs(kwargs):
    """Returns the attributes of an executable that the Fortran library compiles with."""
    return {key: value for key, value in kwargs.items() if key in LIBRARY_ATTRS or key in SHARED_ATTRS}

def fortran_link_kwargs(kwargs):
    """Returns the attributes of an executable that the C++ link rule takes."""
    return {key: value for key, value in kwargs.items() if key not in LIBRARY_ATTRS}
