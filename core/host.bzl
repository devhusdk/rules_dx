"""Maps Bazel's host os name and arch to the platform key."""

visibility(["//android/...", "//appimage/...", "//core/...", "//haskell/...", "//java/...", "//platforms/...", "//qt/...", "//swift/..."])

_OSES = {"linux": "linux", "mac os x": "macos"}

_ARCHES = {"aarch64": "arm64", "amd64": "x86_64", "arm64": "arm64", "x86_64": "x86_64"}

def host_cell_of(os_name, arch):
    """Returns the platform key of the host."""
    name = os_name.lower()
    name = "windows" if name.startswith("windows") else _OSES.get(name, name)
    return name + "_" + _ARCHES.get(arch, arch)

def host_cell(rctx):
    """Returns the host cell of a repository_ctx or module_ctx."""
    return host_cell_of(rctx.os.name, rctx.os.arch)
