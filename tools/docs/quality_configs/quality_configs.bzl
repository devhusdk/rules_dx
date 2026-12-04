"""Renders docs/quality-configs.md from core/quality/tools.bzl."""

load("@bazel_lib//lib:write_source_files.bzl", "write_source_files")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//core/quality:tools.bzl", "TOOLS")

_UNGENERATED_EXT = {"biome": "json"}

_INTRO = [
    "# Quality configs",
    "",
    "rules_dx ships one strict config per tool. To change it, point the tool at your own config: edit the tool's native file at your repo root. The [quality page](cli/commands/quality.md) lists the file each tool reads.",
    "",
    "| Tool | Source | Native file | Shipped config |",
    "| --- | --- | --- | --- |",
]

def _native(config):
    names = config.files or [("*" + suffix) if suffix.startswith(".") else suffix for suffix in config.suffixes]
    return ", ".join(["`%s`" % name for name in names])

def quality_configs_page():
    """Returns the lines of docs/quality-configs.md."""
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
    return _INTRO + rows

def quality_configs_docs(name, page):
    """Declares the update target and currency test for the quality configs page."""
    write_file(
        name = name + "_page",
        out = name + "_page.md",
        content = quality_configs_page() + [""],
    )
    write_source_files(
        name = name,
        files = {page: ":" + name + "_page"},
    )
