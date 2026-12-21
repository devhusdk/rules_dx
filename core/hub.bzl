"""Renders the select and config_setting text of generated hub BUILD files."""

visibility(["//cc/...", "//cli/...", "//core/...", "//qt/...", "//scala/...", "//terraform/...", "//tools/...", "//typescript/..."])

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

def unsupported_branches(platforms):
    """Returns the (condition, value) pairs routing each named config_setting to the unsupported target."""
    return [(":" + platform, ":" + UNSUPPORTED_TARGET) for platform in platforms]

def render_unsupported_target():
    """Returns the target unsupported branches select; it is incompatible everywhere, so its dependents are skipped there."""
    return "\n".join([
        "filegroup(",
        "    name = {},".format(repr(UNSUPPORTED_TARGET)),
        "    target_compatible_with = [{}],".format(repr("@platforms//:incompatible")),
        ")",
    ])
