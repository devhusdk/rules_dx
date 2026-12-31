"""Renders the tool config table of the quality configs page from tools.bzl."""

load(":curated_defaults.bzl", "CURATED_DEFAULTS", "off_rows")
load(":root_config.bzl", "root_name")
load(":tool_defs.bzl", "applies_in_folder")
load(":tools.bzl", "TOOLS")
load(":workspace_repo.bzl", "CLIPPY_FILES", "config_candidates")

visibility(["//tools/docs/quality_configs"])

_HEADER = [
    "| Tool | Root file | File you can bind | `dx config override` writes | Works in a subfolder |",
    "| --- | --- | --- | --- | --- |",
]

def _names(names):
    return ", ".join(["`%s`" % name for name in names]) or "none"

def _root_files(config):
    return CLIPPY_FILES if config.kind == "flags" else config_candidates(config)

def _override(tool):
    if not tool.config.ext or tool.config.base_files:
        return []
    return [root_name(tool)] if tool.config.extend_base else config_candidates(tool.config)[:1]

def _tool_cell(tools):
    return ", ".join(["`%s`" % tool for tool in tools]) if tools else "disabled"

def default_tools_table():
    """Returns the default tools table, one line per element."""
    rows = [
        "| Family | Format | Lint | Typecheck |",
        "| --- | --- | --- | --- |",
    ]
    for family, entry in CURATED_DEFAULTS.items():
        rows.append("| `%s` | %s | %s | %s |" % (
            family,
            _tool_cell(entry["format"]),
            _tool_cell(entry["lint"]),
            _tool_cell(entry["typecheck"]),
        ))
    return rows

def off_tools_list(tools = TOOLS):
    """Returns a list item for each tool that does not run by default, with the reason."""
    return [
        "- `%s`, %s of `%s`: %s" % (
            record["tool"],
            record["capability"],
            record["family"],
            record["off"] if "off" in record else "`%s` writes the same files." % record["collides_with"],
        )
        for record in off_rows(tools)
    ]

def tool_config_table():
    """Returns the tool config table, one line per element."""
    return _HEADER + [
        "| `%s` | %s | %s | %s | %s |" % (
            tool.id,
            _names(_root_files(tool.config)),
            _names([("*" + suffix) if suffix.startswith(".") else suffix for suffix in tool.config.suffixes]),
            _names(_override(tool)),
            "yes" if applies_in_folder(tool.config) else "no",
        )
        for tool in sorted(TOOLS, key = lambda tool: tool.id)
        if tool.config.kind != "none"
    ]

def config_source_list():
    """Returns a list item for each shipped config that builds on an upstream rule set."""
    return [
        "- `%s`: %s" % (tool.id, tool.config.config_source)
        for tool in sorted(TOOLS, key = lambda tool: tool.id)
        if tool.config.ships_config and tool.config.config_source != "dx"
    ]
