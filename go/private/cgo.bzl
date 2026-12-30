"""Picks the MinGW platform for cgo on Windows and checks the resolved C++ toolchain."""

load("//cc/private/toolchain:bindings.bzl", "cc_compiler_identity")
load("//core:mingw.bzl", "mingw_platforms")

visibility(["//go/tests"])

WINDOWS_CGO_FLAG = str(Label("//go:windows_cgo"))

_NEEDS_GNU = "cgo needs the MinGW (GNU) ABI on Windows"

_REMEDY = "Build for a rules_dx Windows platform without --@rules_dx//go:windows_cgo=False, or set cgo = False"

def windows_cgo_retarget(settings, platforms):
    """The retarget of the Go wrapper transitions."""
    return mingw_platforms(settings[WINDOWS_CGO_FLAG], platforms)

def missing_cgo_toolchain_error(windows, missing_language):
    """Returns why cgo has no C++ toolchain, given whether the target is Windows and the text for a workspace without C, or ""."""
    reason = "cgo = True needs a C++ toolchain. "
    if windows:
        reason = _NEEDS_GNU + ". " + _REMEDY + ". "
    return reason + (missing_language or "None is registered for the target platform.")

def cgo_toolchain_error(compiler, target):
    """Returns why cgo cannot use this compiler, or "" when it can."""
    if cc_compiler_identity(compiler, target).abi != "msvc":
        return ""
    return (
        _NEEDS_GNU + ". The C++ toolchain is " + compiler + " for " + target + ". " +
        "rules_go would build the package without cgo. " + _REMEDY + "."
    )
