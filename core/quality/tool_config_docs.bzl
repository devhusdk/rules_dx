"""Renders the tool config table of the quality configs page from tools.bzl."""

load(":curated_defaults.bzl", "CROSS_FAMILY_TOOLS", "CURATED_DEFAULTS")
load(":tools.bzl", "TOOLS")

visibility(["//tools/docs/quality_configs"])

_HEADER = [
    "| Tool | Level | Native file(s) | Base | Config source | Shared with |",
    "| --- | --- | --- | --- | --- | --- |",
]

def _curated():
    ids = {tool: True for tool in CROSS_FAMILY_TOOLS}
    for entry in CURATED_DEFAULTS.values():
        for tools in entry.values():
            for tool in tools:
                ids[tool] = True
    return ids

def _files(config):
    if config.files:
        return ", ".join(["`%s`" % file for file in config.files])
    return ", ".join(["`*%s`" % suffix if suffix.startswith(".") else "`%s`" % suffix for suffix in config.suffixes])

def _base(config):
    if config.extends_syntax:
        return "extends"
    if config.ext:
        return "override copy"
    return "none"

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

def tool_config_table():
    """Returns the generated table, one line per element."""
    curated = _curated()
    shared = {}
    for tool in TOOLS:
        if tool.config.shared and tool.config.files:
            shared.setdefault(tool.config.files[0], []).append(tool.id)
    rows = []
    for tool in sorted(TOOLS, key = lambda tool: tool.id):
        config = tool.config
        if config.kind == "none":
            continue
        others = [id for id in shared.get(config.files[0] if config.files else "", []) if id != tool.id]
        rows.append("| `%s` | %s | %s | %s | %s | %s |" % (
            tool.id,
            "curated" if tool.id in curated else "catalog",
            _files(config),
            _base(config),
            config.config_source if config.ships_config else "",
            ", ".join(["`%s`" % id for id in others]),
        ))
    return _HEADER + rows
