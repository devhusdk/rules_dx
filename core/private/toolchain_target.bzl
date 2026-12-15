"""Renders one toolchain() target without loading anything, for repository rules."""

visibility("public")

_PLATFORM_ALIASES = {
    "platforms//cpu:arm": "//cpu:aarch32",
    "platforms//cpu:arm64": "//cpu:aarch64",
    "platforms//os:macos": "//os:osx",
}

_TOOLCHAIN_TYPE_ALIASES = {
    "rules_cc//cc:toolchain_type": "@bazel_tools//tools/cpp:toolchain_type",
}

def _alias_key(label):
    repo, sep, path = label.lstrip("@").partition("//")
    return repo.removesuffix("+") + sep + path

def _constraint_value(label):
    """Returns label, or the constraint_value it aliases so Bazel can analyze the toolchain once for every configuration."""
    actual = _PLATFORM_ALIASES.get(_alias_key(label))
    return label if actual == None else label[:label.index("//")] + actual

def _toolchain_type(label):
    """Returns label, or the toolchain_type it aliases: rules_cc's is an alias unless BAZEL_INCOMPATIBLE_TOOLCHAIN_TYPES_IN_RULES is set, which rules_dx never sets."""
    return _TOOLCHAIN_TYPE_ALIASES.get(_alias_key(label), label)

def toolchain_target(name, toolchain, toolchain_type, exec_compatible_with = None, target_compatible_with = None, target_settings = None, visibility = None):
    """Returns one toolchain() target; attributes left as None are omitted."""
    lines = ["toolchain(", "    name = {},".format(repr(name))]
    for attr, value in [
        ("exec_compatible_with", None if exec_compatible_with == None else [_constraint_value(label) for label in exec_compatible_with]),
        ("target_compatible_with", None if target_compatible_with == None else [_constraint_value(label) for label in target_compatible_with]),
        ("target_settings", target_settings),
    ]:
        if value != None:
            lines.append("    {} = {},".format(attr, repr(list(value))))
    lines.append("    toolchain = {},".format(repr(toolchain)))
    lines.append("    toolchain_type = {},".format(repr(_toolchain_type(toolchain_type))))
    if visibility != None:
        lines.append("    visibility = {},".format(repr(list(visibility))))
    lines.append(")")
    return "\n".join(lines) + "\n"
