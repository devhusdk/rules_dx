"""Platform key lookups in the platform table."""

load("//core/modules:platform_keys.bzl", "HOST_PLATFORMS", "PLATFORMS")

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
    if key not in PLATFORMS:
        fail("platform key " + repr(key) + " is not in platforms/platforms.json")
    return list(PLATFORMS[key]["constraints"])

def exe_suffix(windows):
    """Returns `.exe` on Windows and the empty string elsewhere."""
    return ".exe" if windows else ""

def platform_name(key, scheme, default = None):
    """Returns the name a platform key has in an ecosystem's naming scheme, or default when it has none."""
    name = PLATFORMS.get(key, {}).get("names", {}).get(scheme, default)
    if name == None:
        fail("platform " + repr(key) + " has no " + repr(scheme) + " name in platforms/platforms.json")
    return name
