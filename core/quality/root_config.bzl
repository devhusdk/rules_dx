"""The root config file that dx writes for a tool, and the shipped base that it extends."""

visibility(["//core/quality"])

BASES_DIR = ".cache/dx/config"

_HEADER = "Made by dx, ignored by git. Edit it to make it yours, then run dx and commit it."

def shipped_path(tool):
    """Returns the path of a tool's shipped config below core/quality/configs, or an empty string."""
    config = tool.config
    return "%s/config.%s" % (config.config_dir or tool.id, config.ext) if config.ext else ""

def base_path(tool):
    """Returns the workspace path at which a config extends the tool's shipped base, or None."""
    config = tool.config
    if config.kind != "file" or not config.ships_config or not config.ext:
        return None
    return "%s/%s/base.%s" % (BASES_DIR, config.config_dir or tool.id, config.ext)

def root_name(tool):
    """Returns the name of the root config that dx writes for a tool, or an empty string."""
    config = tool.config
    return [
        name
        for name in config.files
        if not name.startswith(".") and name.endswith("." + config.ext)
    ][0] if config.extend_base else ""

def root_text(tool):
    """Returns the text of the root config that only extends the tool's base, or an empty string."""
    config = tool.config
    if not config.extend_base:
        return ""
    header = "%s %s\n" % (config.comment, _HEADER) if config.comment else ""
    return header + config.extend_base.replace("{base}", base_path(tool))
