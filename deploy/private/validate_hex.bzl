"""Validators for the hex deploy rule."""

load(":validate.bzl", "ALNUM", "VERSION_CHARS", "charset_check")

visibility("private")

HEX_TOOLS = ["mix", "rebar3"]

hex_name_error = charset_check("hex_deploy", "package name", ALNUM + "_", "a non-empty name (for example 'hex_demo')", "only [A-Za-z0-9_]")

hex_version_error = charset_check("hex_deploy", "version", VERSION_CHARS, "a non-empty version (for example '0.0.0')", "only [A-Za-z0-9._-+]")

def hex_tool_error(tool):
    """Validates one Hex build tool value."""
    if tool not in HEX_TOOLS:
        return ("hex_deploy: invalid tool '" + str(tool) +
                "': want one of " + ", ".join(HEX_TOOLS))
    return ""
