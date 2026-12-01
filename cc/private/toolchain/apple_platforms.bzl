"""The Apple device and simulator platforms the C toolchain hub names, so the hub loads nothing from apple_support."""

# Same rows as APPLE_PLATFORMS_CONSTRAINTS in apple_support; //apple/tests:platforms_match_apple_support compares them.
APPLE_PLATFORMS = {
    "darwin_arm64": ("macos", "arm64", "device"),
    "darwin_arm64e": ("macos", "arm64e", "device"),
    "darwin_x86_64": ("macos", "x86_64", "device"),
    "ios_arm64": ("ios", "arm64", "device"),
    "ios_arm64e": ("ios", "arm64e", "device"),
    "ios_x86_64": ("ios", "x86_64", "simulator"),
    "ios_sim_arm64": ("ios", "arm64", "simulator"),
    "tvos_arm64": ("tvos", "arm64", "device"),
    "tvos_x86_64": ("tvos", "x86_64", "simulator"),
    "tvos_sim_arm64": ("tvos", "arm64", "simulator"),
    "visionos_arm64": ("visionos", "arm64", "device"),
    "visionos_sim_arm64": ("visionos", "arm64", "simulator"),
    "watchos_arm64": ("watchos", "arm64", "simulator"),
    "watchos_device_arm64": ("watchos", "arm64", "device"),
    "watchos_device_arm64e": ("watchos", "arm64e", "device"),
    "watchos_arm64_32": ("watchos", "arm64_32", "device"),
    "watchos_x86_64": ("watchos", "x86_64", "simulator"),
}

def apple_constraints(arch):
    """Returns the constraint labels of the Apple platform arch."""
    os, cpu, kind = APPLE_PLATFORMS[arch]
    return ["@platforms//os:" + os, "@platforms//cpu:" + cpu, str(Label("@apple_support//constraints:" + kind))]
