"""The os and cpu constraint values of each platform key."""

visibility("public")

PLATFORM_CONSTRAINTS = {
    "android_aarch64": ["@platforms//os:android", "@platforms//cpu:aarch64"],
    "android_arm32": ["@platforms//os:android", "@platforms//cpu:armv7"],
    "android_x86_64": ["@platforms//os:android", "@platforms//cpu:x86_64"],
    "ios_aarch64": ["@platforms//os:ios", "@platforms//cpu:aarch64"],
    "ios_sim_aarch64": ["@platforms//os:ios", "@platforms//cpu:aarch64"],
    "ios_sim_x86_64": ["@platforms//os:ios", "@platforms//cpu:x86_64"],
    "linux_aarch64": ["@platforms//os:linux", "@platforms//cpu:aarch64"],
    "linux_x86_64": ["@platforms//os:linux", "@platforms//cpu:x86_64"],
    "macos_aarch64": ["@platforms//os:macos", "@platforms//cpu:aarch64"],
    "macos_x86_64": ["@platforms//os:macos", "@platforms//cpu:x86_64"],
    "wasip1_wasm32": ["@platforms//os:wasi", "@platforms//cpu:wasm32"],
    "web_wasm32": ["@platforms//os:none", "@platforms//cpu:wasm32"],
    "windows_aarch64": ["@platforms//os:windows", "@platforms//cpu:aarch64"],
    "windows_x86_64": ["@platforms//os:windows", "@platforms//cpu:x86_64"],
}

def spelled_key(key):
    """Returns the platform key with an arm64 cpu spelled aarch64."""
    return key.removesuffix("_arm64") + "_aarch64" if key.endswith("_arm64") else key

def cell_constraints(key):
    """Returns the os and cpu constraint values of a platform key."""
    spelled = spelled_key(key)
    if spelled not in PLATFORM_CONSTRAINTS:
        fail("platform key " + repr(key) + " has no constraints in core/private/platform_constraints.bzl")
    return list(PLATFORM_CONSTRAINTS[spelled])
