"""The root config file that dx writes for a tool, and the shipped base that it extends."""

visibility(["//core/quality/...", "//javascript/private/quality"])

BASES_DIR = ".cache/dx/config"

_HEADER = "Made by dx, ignored by git. Edit it to make it yours, then run dx and commit it."

def _config_folder(tool):
    return tool.config.config_dir or tool.id

def base_path(tool):
    """Returns the workspace path at which a config extends the tool's shipped base, or None."""
    config = tool.config
    if config.kind != "file" or not config.ships_config or not config.ext:
        return None
    return "%s/%s/%s" % (BASES_DIR, _config_folder(tool), config.base_file or "base." + config.ext)

def shipped_files(tool):
    """Maps the workspace path of each file that dx writes for a tool's base, the base first, to its path below core/quality/configs."""
    base = base_path(tool)
    if not base:
        return {}
    config = tool.config
    folder = _config_folder(tool)
    return {base: "%s/%s" % (folder, config.base_file or "config." + config.ext)} | {
        "%s/%s/%s" % (BASES_DIR, folder, file): "%s/%s" % (folder, file)
        for file in config.base_files
    }

def root_name(tool):
    """Returns the name of the root config that dx writes for a tool, or an empty string."""
    config = tool.config
    return config.root_name or [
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
    folder = "%s/%s" % (BASES_DIR, _config_folder(tool))
    return header + config.extend_base.replace("{base}", base_path(tool)).replace("{folder}", folder)
