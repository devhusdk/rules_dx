"""Renders the select and config_setting text of generated hub BUILD files."""

visibility("//...")

UNSUPPORTED_TARGET = "dx_unsupported"

def render_select(branches, default = None, no_match_error = None):
    """Returns the select text for an attribute value from (condition, value) pairs, an optional default and an optional no_match_error."""
    lines = ["select({"]
    for condition, value in branches:
        lines.append("        {}: {},".format(repr(condition), repr(value)))
    if default != None:
        lines.append("        {}: {},".format(repr("//conditions:default"), repr(default)))
    if no_match_error:
        lines.append("    }}, no_match_error = {})".format(repr(no_match_error)))
    else:
        lines.append("    })")
    return "\n".join(lines)

def render_config_settings(settings, visibility = None, flag_values = {}):
    """Returns one config_setting per name in settings, a dict of name to constraint values, each also matching flag_values, separated by blank lines."""
    blocks = []
    for name, constraint_values in settings.items():
        lines = ["config_setting(", "    name = {},".format(repr(name)), "    constraint_values = ["]
        lines += ["        {},".format(repr(value)) for value in constraint_values]
        lines.append("    ],")
        if flag_values:
            lines.append("    flag_values = {},".format(repr(flag_values)))
        if visibility != None:
            lines.append("    visibility = {},".format(repr(visibility)))
        lines.append(")")
        blocks.append("\n".join(lines))
    return "\n\n".join(blocks)

def render_unsupported_target(labels, name = UNSUPPORTED_TARGET):
    """Returns the target an unsupported platform's branch selects, incompatible everywhere through the labels of unsupported() in //core:cells.bzl, so its dependents are skipped there."""
    return "\n".join([
        "filegroup(",
        "    name = {},".format(repr(name)),
        "    target_compatible_with = {},".format(repr(labels)),
        ")",
    ])

def render_probe_hub(toolchains, probe):
    """Returns the BUILD text of a hub with one alias per name in toolchains, a dict of name to label: a toolchain_probe of that name when the config_setting probe matches, else the label."""
    blocks = [
        'load("@rules_dx//core:toolchain_probe.bzl", "toolchain_probe")',
        'package(default_visibility = ["//visibility:public"])',
    ]
    for name, toolchain in toolchains.items():
        blocks += [
            "\n".join([
                "toolchain_probe(",
                "    name = {},".format(repr("probe_" + name)),
                "    toolchain = {},".format(repr(name)),
                ")",
            ]),
            "\n".join([
                "alias(",
                "    name = {},".format(repr(name)),
                "    actual = {},".format(render_select([(probe, ":probe_" + name)], toolchain)),
                ")",
            ]),
        ]
    return "\n\n".join(blocks) + "\n"
