"""Renders one toolchain() target without loading anything, for repository rules."""

visibility("public")

_PLATFORM_ALIASES = {
    "platforms//cpu:arm": "//cpu:aarch32",
    "platforms//cpu:arm64": "//cpu:aarch64",
    "platforms//os:macos": "//os:osx",
}

def _constraint_value(label):
    """Returns label, or the constraint_value it aliases so Bazel can analyze the toolchain once for every configuration."""
    actual = _PLATFORM_ALIASES.get(label.lstrip("@"))
    return label if actual == None else label[:label.index("//")] + actual

def toolchain_target(name, toolchain, toolchain_type, exec_compatible_with = None, target_compatible_with = None, target_settings = None, reset_settings = None, visibility = None):
    """Returns one toolchain() target; attributes left as None are omitted."""
    lines = ["toolchain(", "    name = {},".format(repr(name))]
    for attr, value in [
        ("exec_compatible_with", None if exec_compatible_with == None else [_constraint_value(label) for label in exec_compatible_with]),
        ("target_compatible_with", None if target_compatible_with == None else [_constraint_value(label) for label in target_compatible_with]),
        ("target_settings", target_settings),
        ("reset_settings", reset_settings),
    ]:
        if value != None:
            lines.append("    {} = {},".format(attr, repr(list(value))))
    lines.append("    toolchain = {},".format(repr(toolchain)))
    lines.append("    toolchain_type = {},".format(repr(toolchain_type)))
    if visibility != None:
        lines.append("    visibility = {},".format(repr(list(visibility))))
    lines.append(")")
    return "\n".join(lines) + "\n"
