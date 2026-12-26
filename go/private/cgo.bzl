"""Checks that the resolved C++ toolchain can build cgo."""

load("//cc/private/toolchain:bindings.bzl", "cc_compiler_identity")
load("//core/platforms:limits.bzl", "LIMITS")

visibility(["//go/tests"])

def missing_cgo_toolchain_error(windows, missing_language):
    """Returns why cgo has no C++ toolchain, given whether the target is Windows and the text for a workspace without C, or ""."""
    reason = "cgo = True needs a C++ toolchain. "
    if windows:
        reason = LIMITS["go_cgo"]["reason"] + ". Set cgo = False, or register a gcc or clang toolchain with the GNU ABI. "
    return reason + (missing_language or "None is registered for the target platform.")

def cgo_toolchain_error(compiler, target):
    """Returns why cgo cannot use this compiler, or "" when it can."""
    if cc_compiler_identity(compiler, target).abi != "msvc":
        return ""
    return (
        LIMITS["go_cgo"]["reason"] + ". The C++ toolchain is " + compiler + " for " + target + ". " +
        "rules_go would build the package without cgo. " +
        "Select a gcc or clang toolchain with the GNU ABI, or set cgo = False."
    )
