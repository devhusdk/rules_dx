"""The `<os>_<cpu>` platform key that lang.json and every pins.json use, and the constraints it names."""

visibility("public")

_OS_CONSTRAINTS = {
    "linux": "@platforms//os:linux",
    "macos": "@platforms//os:macos",
    "windows": "@platforms//os:windows",
}

_CPU_CONSTRAINTS = {
    "arm64": "@platforms//cpu:aarch64",
    "x86_64": "@platforms//cpu:x86_64",
}

def platform_key(key):
    """Returns (os, cpu) of a platform key such as "linux_x86_64"."""
    os, _, cpu = key.partition("_")
    if os not in _OS_CONSTRAINTS or cpu not in _CPU_CONSTRAINTS:
        fail("platform key " + repr(key) + " is not <os>_<cpu> with os in " + ", ".join(sorted(_OS_CONSTRAINTS)) + " and cpu in " + ", ".join(sorted(_CPU_CONSTRAINTS)))
    return os, cpu

def platform_constraints(key):
    """Returns the @platforms os and cpu constraint values a platform key names."""
    os, cpu = platform_key(key)
    return [_OS_CONSTRAINTS[os], _CPU_CONSTRAINTS[cpu]]
