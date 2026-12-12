"""The os and cpu constraint values of each platform key."""

load("//core/modules:platforms.bzl", "PLATFORMS")

visibility("public")

_SPELLED = {key.removesuffix("_arm64") + "_aarch64" if key.endswith("_arm64") else key: value["constraints"] for key, value in PLATFORMS.items()}

def cell_constraints(key):
    """Returns the os and cpu constraint values of a platform key."""
    spelled = key.removesuffix("_arm64") + "_aarch64" if key.endswith("_arm64") else key
    if spelled not in _SPELLED:
        fail("platform key " + repr(key) + " has no constraints in core/modules/platforms.bzl")
    return list(_SPELLED[spelled])
