"""The rules_dx platform names with their OS, CPU and owner."""

load("//core:host.bzl", "host_cell_of")
load("//core/modules:platforms.bzl", TABLE = "PLATFORMS")

visibility(["//platforms/..."])

PLATFORMS = {
    name: struct(os = row["os"], cpu = row["cpu"], owner = row["owner"], constraints = row["constraints"])
    for name, row in TABLE.items()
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

def matches(entry, name):
    """Returns whether a platforms entry, a full or OS-only name, covers the platform name."""
    if entry == name:
        return True
    return entry in OS_NAMES and name in PLATFORMS and PLATFORMS[name].os == entry

def full_name(entry, platforms):
    """Returns the platform name an entry moves to; an OS-only entry takes its first listed full name, else its OS default."""
    if entry in PLATFORMS:
        return entry
    listed = [name for name in platforms if name in PLATFORMS and PLATFORMS[name].os == entry]
    if listed:
        return listed[0]
    return OS_DEFAULTS.get(entry) or [name for name in sorted(PLATFORMS) if PLATFORMS[name].os == entry][0]

def platforms_error(platforms, native):
    """Returns why a platforms list is invalid, or "" when it is valid."""
    seen = {}
    for entry in platforms:
        if entry in seen:
            return "platforms lists {} twice".format(entry)
        seen[entry] = True
        if entry in PLATFORMS:
            continue
        if entry not in OS_NAMES:
            return "unknown platform {}: use one of {}".format(entry, ", ".join(sorted(PLATFORMS.keys() + OS_NAMES)))
        if native:
            cpus = [name for name in sorted(PLATFORMS) if PLATFORMS[name].os == entry]
            return "{} needs a cpu: {}".format(entry, " or ".join(cpus))
    return ""
