"""Picks the MinGW platform for cgo on Windows and checks the resolved C++ toolchain."""

load("//cc/private/toolchain:bindings.bzl", "cc_compiler_identity")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

visibility(["//go/tests"])

WINDOWS_CGO_FLAG = str(Label("//go:windows_cgo"))

_MINGW_PLATFORMS = {str(Label("//tools/platforms:windows_msvc_host")): str(Label("//tools/platforms:windows_mingw_host"))} | {
    str(Label("//tools/platforms:" + name)): str(Label("//tools/platforms:" + name + "_mingw"))
    for name in HOST_PLATFORMS
    if PLATFORMS[name]["os"] == "windows"
}

_PLATFORMS = "//command_line_option:platforms"

RUST_LINKER_PREFERENCE = str(Label("@rules_rust//rust/settings:toolchain_linker_preference"))

_NEEDS_GNU = "cgo needs the MinGW (GNU) ABI on Windows"

_REMEDY = "Build for a rules_dx Windows platform without --@rules_dx//go:windows_cgo=False, or set cgo = False"

def mingw_platforms(enabled, platforms):
    """Returns the MinGW platforms that replace platforms when enabled, or None to keep them."""
    if not enabled or not [p for p in platforms if p in _MINGW_PLATFORMS]:
        return None
    return [_MINGW_PLATFORMS.get(p, p) for p in platforms]

def windows_cgo_retarget(settings, platforms):
    """The retarget of the Go wrapper transitions."""
    return mingw_platforms(settings[WINDOWS_CGO_FLAG], platforms)

def windows_cgo_settings(settings, _attr, moved):
    """The implementation of the Go wrapper transitions: Rust links MinGW targets with the C toolchain."""
    platforms = [str(p) for p in moved or settings[_PLATFORMS]]
    platforms = mingw_platforms(settings[WINDOWS_CGO_FLAG], platforms) or platforms
    mingw = [p for p in platforms if p in _MINGW_PLATFORMS.values()]
    return {RUST_LINKER_PREFERENCE: "none" if mingw else settings[RUST_LINKER_PREFERENCE]}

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
