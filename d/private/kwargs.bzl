"""Platform guard and strict compile flags for the D macros."""

load("//core:entry.bzl", "dx_rejection")
load("//core:platform_support.bzl", "compatible_with", "lang_support")
load("//core:wrapper.bzl", "dx_language_kwargs", "dx_warnings_flags")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS")

visibility(["//d/tests", "//d/tests/fixtures/d_app/diagnostics"])

D_CELLS = sorted(LDC_CELLS.keys())

PLATFORM_SUPPORT = lang_support("d", LDC_CELLS)

D_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

_UNCHECKED_DOPTS = ["-release", "--release", "-boundscheck=off", "--boundscheck=off"]

def d_unchecked_dopts(dopts):
    """Returns the dopts that turn off bounds, assert or contract checks."""

    if type(dopts) != "list":
        return []
    return [flag for flag in dopts if flag in _UNCHECKED_DOPTS]

def d_dopts_rejection(kind, name, kwargs):
    """Returns the rejection for dopts that turn off checks without allow_unchecked_dopts, or None."""
    unchecked = d_unchecked_dopts(kwargs.get("dopts"))
    if not unchecked or kwargs.get("allow_unchecked_dopts", False):
        return None
    return dx_rejection(kind, name, "turns off bounds and contract checks with dopts {}; set allow_unchecked_dopts = True to allow it.".format(", ".join(unchecked)))

def d_kwargs(kind, name, kwargs):
    """Returns kwargs with strict warnings and the D platform guard appended."""
    rejection = d_dopts_rejection(kind, name, kwargs)
    if rejection != None:
        fail(rejection)
    out = dict(kwargs)
    out.pop("allow_unchecked_dopts", None)
    return dx_language_kwargs(dx_warnings_flags(out, "dopts", ["-w", "-de"]), D_COMPATIBLE_WITH)
