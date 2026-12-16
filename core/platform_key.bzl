"""The platform key and the constraints it names."""

load(":platform_table.bzl", _exe_suffix = "exe_suffix", _platform_constraints = "platform_constraints", _platform_key = "platform_key", _platform_name = "platform_name")

visibility("public")

exe_suffix = _exe_suffix
platform_constraints = _platform_constraints
platform_key = _platform_key
platform_name = _platform_name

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
