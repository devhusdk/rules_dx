"""The Apple device and simulator platforms the C and Swift toolchains name."""

visibility([
    "//apple/tests",
    "//cc/tests",
    "//swift/private/toolchain",
])

APPLE_PLATFORMS = {
    "darwin_arm64": ("osx", "aarch64", "device"),
    "darwin_arm64e": ("osx", "arm64e", "device"),
    "darwin_x86_64": ("osx", "x86_64", "device"),
    "ios_arm64": ("ios", "aarch64", "device"),
    "ios_arm64e": ("ios", "arm64e", "device"),
    "ios_x86_64": ("ios", "x86_64", "simulator"),
    "ios_sim_arm64": ("ios", "aarch64", "simulator"),
    "tvos_arm64": ("tvos", "aarch64", "device"),
    "tvos_x86_64": ("tvos", "x86_64", "simulator"),
    "tvos_sim_arm64": ("tvos", "aarch64", "simulator"),
    "visionos_arm64": ("visionos", "aarch64", "device"),
    "visionos_sim_arm64": ("visionos", "aarch64", "simulator"),
    "watchos_arm64": ("watchos", "aarch64", "simulator"),
    "watchos_device_arm64": ("watchos", "aarch64", "device"),
    "watchos_device_arm64e": ("watchos", "arm64e", "device"),
    "watchos_arm64_32": ("watchos", "arm64_32", "device"),
    "watchos_x86_64": ("watchos", "x86_64", "simulator"),
}

def apple_constraints(arch):
    """Returns the constraint labels of the Apple platform arch."""
    os, cpu, kind = APPLE_PLATFORMS[arch]
    return ["@platforms//os:" + os, "@platforms//cpu:" + cpu, str(Label("@apple_support//constraints:" + kind))]
