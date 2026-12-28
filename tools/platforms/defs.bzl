"""Constraints the CI host platforms add on top of @platforms//host, and the rules_dx platform of this host."""

load("@dx_platforms//:host.bzl", "HOST")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

visibility(["//core", "//core/tests", "//qt/tests", "//tools/docs/support_matrix"])

WINDOWS_MSVC_HOST_CONSTRAINTS = ["@llvm//constraints/windows/abi:msvc"]

WINDOWS_MINGW_CONSTRAINTS = [
    "@llvm//constraints/windows/abi:gnullvm",
    "@llvm//constraints/windows/crt:msvcrt",
]

HOST_PLATFORM = Label("//tools/platforms:" + HOST) if HOST in HOST_PLATFORMS else Label("@platforms//host")

def moved_host_platform(name):
    """Returns the Label of the platform a build for one host platform name moves to: Windows builds use the MSVC ABI only on a Windows host, which has the MSVC tools."""
    cross = PLATFORMS[name]["os"] == "windows" and not HOST.startswith("windows_")
    return Label("//tools/platforms:" + name + ("_no_msvc" if cross else ""))
