"""The rules_dx platform names with their OS, CPU and owner."""

load("//core:host.bzl", "host_cell_of")
load("//core/modules:platforms.bzl", TABLE = "PLATFORMS")

visibility(["//core/modules", "//platforms/..."])

PLATFORMS = {
    name: struct(os = row["os"], cpu = row["cpu"], owner = row["owner"], constraints = row["constraints"])
    for name, row in TABLE.items()
} | {
    name + "_" + libc: struct(os = row["os"], cpu = row["cpu"], owner = row["owner"], constraints = row["constraints"] + variant["constraints"])
    for name, row in TABLE.items()
    for libc, variant in row["libc"].items()
}

OS_NAMES = sorted({row.os: True for row in PLATFORMS.values()}.keys())

OS_DEFAULTS = {
    "android": "android_arm64",
    "ios": "ios_arm64",
    "linux": "linux_x86_64",
    "macos": "macos_arm64",
    "windows": "windows_x86_64",
}

GROUPS = {
    "apple": ["ios", "macos"],
    "posix": ["android", "ios", "linux", "macos"],
    "wasm": ["wasip1", "web"],
}

def name_constraints(name):
    """Returns the constraints that tell the platform apart from every other platform name; the table gives an iOS device and simulator the same ones."""
    if PLATFORMS[name].os != "ios":
        return PLATFORMS[name].constraints
    return PLATFORMS[name].constraints + ["@apple_support//constraints:" + ("device" if name == "ios_arm64" else "simulator")]

def host_name(os_name, arch):
    """Returns the platform name of a host, or "" when rules_dx has no name for it."""
    name = host_cell_of(os_name, arch)
    return name if name in PLATFORMS and PLATFORMS[name].owner == "core" else ""

def host_error(os_name, arch):
    """Returns why rules_dx cannot run on a host, or "" when nothing is known against it."""
    if host_cell_of(os_name, arch) == "macos_x86_64":
        return "rules_dx does not support Intel Macs (macos_x86_64). On Apple silicon, run the arm64 build of Bazel, not one under Rosetta."
    return ""

def full_name(entry, platforms):
    """Returns the platform name an entry moves to; an OS-only entry takes its first listed full name, else its OS default."""
    if entry in PLATFORMS:
        return entry
    listed = [name for name in platforms if name in PLATFORMS and PLATFORMS[name].os == entry]
    if listed:
        return listed[0]
    return OS_DEFAULTS.get(entry) or [name for name in sorted(PLATFORMS) if PLATFORMS[name].os == entry][0]

def is_label(entry):
    """Returns whether a platforms entry is the label of the caller's own platform."""
    return type(entry) == "Label" or ":" in entry or "/" in entry

def platforms_error(platforms):
    """Returns why a platforms list is invalid, or "" when it is valid."""
    seen = {}
    for entry in platforms:
        if entry in seen:
            return "platforms lists {} twice".format(entry)
        seen[entry] = True
        if entry not in PLATFORMS and entry not in OS_NAMES and not is_label(entry):
            return "unknown platform {}: use one of {}, or the label of your own platform".format(entry, ", ".join(sorted(PLATFORMS.keys() + OS_NAMES)))
    return ""
