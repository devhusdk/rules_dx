"""The iOS platforms the Apple rules build for."""

load("//core/modules:platforms.bzl", "PLATFORMS")

visibility(["//apple/tests"])

def _device(name, cpu):
    return struct(arch = PLATFORMS[name]["cpu"], cpu = cpu, mach_o_platform = "2", sdk = "iphoneos", variant = "device")

def _simulator(name, cpu):
    return struct(arch = PLATFORMS[name]["cpu"], cpu = cpu, mach_o_platform = "7", sdk = "iphonesimulator", variant = "simulator")

IOS_PLATFORMS = {
    "ios_arm64": _device("ios_arm64", "arm64"),
    "ios_sim_arm64": _simulator("ios_sim_arm64", "sim_arm64"),
    "ios_sim_x86_64": _simulator("ios_sim_x86_64", "x86_64"),
}

def ios_platform_errors(kind, names):
    """Returns one error string unless names holds exactly one iOS platform."""
    if len(names) != 1:
        return ["{}: platforms takes exactly one iOS platform, got {}".format(kind, len(names))]
    if names[0] in IOS_PLATFORMS:
        return []
    return [kind + ": platforms takes one of " + ", ".join(IOS_PLATFORMS.keys())]
