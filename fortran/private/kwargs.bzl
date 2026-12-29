"""Default attributes for the Fortran macros."""

load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:platform_support.bzl", "compatible_with", "lang_support")
load("//core:wrapper.bzl", "dx_language_kwargs", "dx_warnings_as_errors")
load("//fortran/private/toolchain:pins.bzl", "FORTRAN_CELLS")

visibility(["//fortran/tests"])

PLATFORM_SUPPORT = lang_support("fortran", FORTRAN_CELLS)

FORTRAN_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

LIBRARY_ATTRS = ["copts", "defines", "deps", "hdrs", "includes", "srcs"]

SHARED_ATTRS = ["tags", "target_compatible_with", "testonly"]

STRICT_COPTS = [
    "-fimplicit-none",
    "-fimplicit-none-ext",
    "-std=f2018",
    "-pedantic",
    "-Wno-f202-x-allocatable-breaking-change",
]

WARNINGS_AS_ERRORS_COPTS = ["-Werror"]

def fortran_strict_copts(kwargs):
    """Returns kwargs without warnings_as_errors, with local_defines in defines and with the strict copts ahead of the user's copts, so a user flag overrides one."""
    out, warning_flags = dx_warnings_as_errors(kwargs, WARNINGS_AS_ERRORS_COPTS)
    out["copts"] = STRICT_COPTS + warning_flags + (out.get("copts") or [])
    local_defines = out.pop("local_defines", None)
    if local_defines:
        out["defines"] = (out.get("defines") or []) + local_defines
    return out

def fortran_package_kwargs(kwargs):
    """Returns the kwargs of a third-party package, without the strict copts and with the qualified Fortran cell in target_compatible_with."""
    out = dx_language_kwargs(kwargs, FORTRAN_COMPATIBLE_WITH)
    out["copts"] = (out.get("copts") or []) + select({
        Label("//fortran:kcov_build"): ["-g"],
        "//conditions:default": [],
    }) + select({
        Label("@llvm//config:fuzzer_enabled"): ["-emit-llvm"],
        "//conditions:default": [],
    })
    return out

def fortran_with_defaults(kwargs):
    """Returns kwargs with the strict copts and the qualified Fortran cell in target_compatible_with."""
    return fortran_package_kwargs(fortran_strict_copts(kwargs))

def fortran_library_kwargs(kwargs):
    """Returns the attributes of an executable that the Fortran library compiles with."""
    return dx_pick_kwargs(kwargs, LIBRARY_ATTRS + SHARED_ATTRS)

def fortran_link_kwargs(kwargs):
    """Returns the attributes of an executable that the C++ link rule takes."""
    return {key: value for key, value in kwargs.items() if key not in LIBRARY_ATTRS}
