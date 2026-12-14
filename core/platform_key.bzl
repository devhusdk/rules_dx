"""The platform key and the constraints it names."""

load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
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
    if key not in PLATFORMS:
        fail("platform key " + repr(key) + " is not in platforms/platforms.json")
    return list(PLATFORMS[key]["constraints"])

def platform_cpu(key):
    """Returns the cpu name of a platform key, read from its @platforms//cpu constraint."""
    for constraint in platform_constraints(key):
        if constraint.startswith("@platforms//cpu:"):
            return constraint.removeprefix("@platforms//cpu:")
    fail("platform key " + repr(key) + " has no @platforms//cpu constraint")

def platform_settings(name, names, visibility = None):
    """Declares one config_setting per platform key, named after the key; name only labels the call."""
    for key in names:
        native.config_setting(
            name = key,
            constraint_values = platform_constraints(key),
            visibility = visibility,
        )

def arch_name(cpu, x86_64 = "x86_64"):
    """Returns arm64 for aarch64 and the given spelling for x86_64, or empty for any other cpu."""
    return {"aarch64": "arm64", "x86_64": x86_64}.get(cpu, "")

def exe_suffix(windows):
    """Returns `.exe` on Windows and the empty string elsewhere."""
    return ".exe" if windows else ""

def on_windows(yes, otherwise):
    """Returns a select of yes on Windows and otherwise elsewhere."""
    return select({Label("@platforms//os:windows"): yes, "//conditions:default": otherwise})

def on_aarch64(yes, otherwise):
    """Returns a select of yes on aarch64 and otherwise elsewhere."""
    return select({Label("@platforms//cpu:aarch64"): yes, "//conditions:default": otherwise})

def on_os(default, windows = None, macos = None, linux = None):
    """Returns a select with a value per named OS and `default` for every other OS."""
    cases = {"//conditions:default": default}
    if windows != None:
        cases[Label("@platforms//os:windows")] = windows
    if macos != None:
        cases[Label("@platforms//os:macos")] = macos
    if linux != None:
        cases[Label("@platforms//os:linux")] = linux
    return select(cases)

def windows_host_only():
    """Returns no constraint on a Windows host and the incompatible constraint elsewhere."""
    return [] if "@platforms//os:windows" in HOST_CONSTRAINTS else [Label("@platforms//:incompatible")]

def only_on(settings):
    """Returns a select that is compatible under any of the settings and incompatible elsewhere."""
    return select({setting: [] for setting in settings} | {"//conditions:default": [Label("@platforms//:incompatible")]})

def except_on(settings):
    """Returns a select that is incompatible under any of the settings and compatible elsewhere."""
    return select({setting: [Label("@platforms//:incompatible")] for setting in settings} | {"//conditions:default": []})

def exe_name(name, windows):
    """Returns the executable file name of a tool."""
    return name + exe_suffix(windows)

def strip_exe(name):
    """Returns the file name without a trailing `.exe`."""
    return name.removesuffix(".exe")

def windows_os_attr():
    """Returns the private attr that carries the Windows OS constraint."""
    return attr.label(default = Label("@platforms//os:windows"))

def target_is_os(ctx, attr_name = "_windows_os"):
    """Reports whether the target platform has the OS constraint held by the named attr."""
    return target_has(ctx, getattr(ctx.attr, attr_name))

def target_has(ctx, constraint):
    """Reports whether the target platform has one constraint value, given as a label attr value."""
    return ctx.target_platform_has_constraint(constraint[platform_common.ConstraintValueInfo])

def target_is_windows(ctx):
    """Reports whether the target platform is Windows."""
    return target_is_os(ctx)

def path_list_separator(windows):
    """Returns the path-list separator of the platform whose Windows-ness is given."""
    return ";" if windows else ":"

SHARED_LIBRARY_SUFFIXES = (".so", ".dylib", ".dll")

def macos_os_attr():
    """Returns the private attr that carries the macOS OS constraint."""
    return attr.label(default = Label("@platforms//os:macos"))

def target_is_macos(ctx):
    """Reports whether the target platform is macOS."""
    return target_is_os(ctx, "_macos")

def platform_name(key, scheme, default = None):
    """Returns the name a platform key has in an ecosystem's naming scheme, or default when it has none."""
    name = PLATFORMS.get(key, {}).get("names", {}).get(scheme, default)
    if name == None:
        fail("platform " + repr(key) + " has no " + repr(scheme) + " name in platforms/platforms.json")
    return name
