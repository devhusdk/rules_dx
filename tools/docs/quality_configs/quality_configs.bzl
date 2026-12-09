"""Renders the quality configs page from core/quality/tools.bzl."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//core/quality:tool_config_docs.bzl", "default_tools_table", "tool_config_table")
load("//core/quality:tools.bzl", "TOOLS")

_UNGENERATED_EXT = {"biome": "json"}

_INTRO = [
    "# Quality configs",
    "",
    "rules_dx ships one strict config per tool. To change it, point the tool at your own config: edit the tool's native file at your repo root. The Native files table lists the file each tool reads.",
    "",
    "| Tool | Source | Native file | Shipped config |",
    "| --- | --- | --- | --- |",
]

_NATIVE_FILES = [
    "",
    "## Native files",
    "",
    "Edit the tool's root file to change a rule. Where the Base column says `extends`, the file extends the dx base, so your edit is the only thing you keep. Where it says `override copy`, the root file is a copy of the base, and you edit the copy.",
    "",
]

_DEFAULT_TOOLS = [
    "",
    "## Default tools",
    "",
    "Each family runs these tools unless `dx.toml` changes them. Families outside this table are opt-in.",
    "",
]

def _native(config):
    names = config.files or [("*" + suffix) if suffix.startswith(".") else suffix for suffix in config.suffixes]
    return ", ".join(["`%s`" % name for name in names])

def quality_configs_page():
    """Returns the lines of the quality configs page."""
    rows = []
    for tool in sorted(TOOLS, key = lambda tool: tool.id):
        config = tool.config
        ext = config.ext or _UNGENERATED_EXT.get(tool.id, "")
        if not config.ships_config or not ext:
            continue
        rows.append("| `%s` | %s | %s | `core/quality/configs/%s/config.%s` |" % (
            tool.id,
            config.config_source,
            _native(config),
            config.config_dir or tool.id,
            ext,
        ))
    return _INTRO + rows + _NATIVE_FILES + tool_config_table() + _DEFAULT_TOOLS + default_tools_table()

def quality_configs_docs(name, page):
    """Declares the generated quality configs page."""
    write_file(
        name = name,
        out = page,
        content = quality_configs_page() + [""],
    )
