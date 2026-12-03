"""The `<os>_<cpu>` platform key that lang.json and every pins.json use, and the constraints it names."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

visibility("public")

def platform_key(key):
    """Returns (os, cpu) of a platform key such as "linux_x86_64"."""
    if key not in HOST_PLATFORMS:
        oses = sorted({PLATFORMS[name]["os"]: True for name in HOST_PLATFORMS}.keys())
        cpus = sorted({PLATFORMS[name]["cpu"]: True for name in HOST_PLATFORMS}.keys())
        fail("platform key " + repr(key) + " is not <os>_<cpu> with os in " + ", ".join(oses) + " and cpu in " + ", ".join(cpus))
    return PLATFORMS[key]["os"], PLATFORMS[key]["cpu"]

def platform_constraints(key):
    """Returns the @platforms os and cpu constraint values a platform key names."""
    platform_key(key)
    return list(PLATFORMS[key]["constraints"])

# buildifier: disable=unnamed-macro
def platform_settings(names, visibility = None):
    """Declares one config_setting per platform key, named after the key."""
    for name in names:
        native.config_setting(
            name = name,
            constraint_values = platform_constraints(name),
            visibility = visibility,
        )
