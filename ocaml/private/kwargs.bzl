"""Default attributes for the OCaml macros."""

load("//core:cells.bzl", "cell_cases", "cells_compatible_with", "unsupported")
load("//core:platform_support.bzl", "lang_cells", "lang_support")
load("//core:wrapper.bzl", "dx_language_kwargs")
load("//core/platforms:limits.bzl", "LIMITS")
load("//ocaml/private/toolchain:cells.bzl", "OCAML_PLATFORM_CELLS")

visibility(["//ocaml/private/tools", "//ocaml/tests", "//tools/prebuilt"])

PLATFORM_SUPPORT = lang_support("ocaml", OCAML_PLATFORM_CELLS)

_TOOLCHAIN = "//ocaml/private/toolchain"

_NATIVE_CELLS = LIMITS["ocaml_native"]["platforms"]

OCAML_COMPATIBLE_WITH = select(cell_cases(_TOOLCHAIN, lang_cells("ocaml"), "ocaml") | {
    Label(_TOOLCHAIN + ":cell_" + cell + "_sys"): unsupported("ocaml_native")
    for cell in lang_cells("ocaml")
    if cell not in _NATIVE_CELLS
})

OCAML_NATIVE_COMPATIBLE_WITH = cells_compatible_with(OCAML_PLATFORM_CELLS, _TOOLCHAIN, _NATIVE_CELLS, "ocaml_native")

COVERAGE_ACTIVE = str(Label("//ocaml/coverage:coverage_active"))

BISECT_DRIVER = str(Label("//ocaml/coverage:bisect_driver"))

BISECT_RUNTIME = str(Label("//ocaml/coverage:bisect_runtime"))

def ocaml_with_defaults(kwargs):
    """Returns kwargs with the qualified OCaml cell appended to target_compatible_with."""
    return dx_language_kwargs(kwargs, OCAML_COMPATIBLE_WITH)

TEST_ONLY_ATTRS = ["flaky", "local", "shard_count", "size", "testonly", "timeout"]

def ocaml_test_upstream_kwargs(kwargs):
    """Returns the test kwargs the upstream executable accepts."""
    return {key: value for key, value in kwargs.items() if key not in TEST_ONLY_ATTRS}

def ocaml_default_module_name(name, sig):
    """Returns the module_name default: the target name unless sig names a signature target."""
    if sig == None or (type(sig) == "string" and sig.endswith(".mli")):
        return name
    return None

def ocaml_coverage_kwargs(kwargs, src, package, coverage_ppx = False):
    """Returns kwargs that run the bisect_ppx instrumenter over src when `bazel coverage` runs."""
    if type(src) != "string" or not src.endswith(".ml"):
        return kwargs
    own_ppx = kwargs.get("ppx") != None
    if own_ppx and not coverage_ppx:
        return kwargs
    out = dict(kwargs)
    if not own_ppx:
        out["ppx"] = select({COVERAGE_ACTIVE: BISECT_DRIVER, "//conditions:default": None})
    loc_args = select({COVERAGE_ACTIVE: ["-loc-filename", package + "/" + src], "//conditions:default": []})
    out["ppx_args"] = (out.get("ppx_args") or []) + loc_args
    out["deps"] = (out.get("deps") or []) + select({COVERAGE_ACTIVE: [BISECT_RUNTIME], "//conditions:default": []})
    out["opts"] = (out.get("opts") or []) + select({COVERAGE_ACTIVE: ["-w", "-33"], "//conditions:default": []})
    return out
