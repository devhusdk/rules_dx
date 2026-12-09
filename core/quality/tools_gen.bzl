"""Renders the Rust tables generated from tools.bzl: the tool ids and the dx config metadata."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load(":tools.bzl", "TOOLS")

visibility(["//cli/...", "//core/..."])

_HEADER = """// Generated from core/quality/tools.bzl.

//! Ids of the tools the quality runner has an adapter for.

/// Ids of the quality tools, sorted.
pub const REAL_TOOLS: &[&str] = &[
"""

def tools_rust():
    """Returns the full text of the generated runner tool list."""
    ids = sorted([tool.id for tool in TOOLS])
    return _HEADER + "".join(['    "%s",\n' % id for id in ids]) + "];\n"

def tools_gen(name, out):
    """Declares the generated tool list as a build output."""
    write_file(
        name = name,
        out = out,
        content = tools_rust().splitlines() + [""],
    )

_CONFIG_HEADER = """// Generated from core/quality/tools.bzl.

//! Config metadata of the tools dx generates configs for.

/// Config metadata of every tool that has a config.
pub const TOOL_CONFIGS: &[ToolConfig] = &[
"""

_CONFIG_STRUCT = """
/// Config metadata of one tool.
#[derive(Debug)]
pub struct ToolConfig {
    /// Whether a repo config must extend the shipped one.
    pub binds_base: bool,
    /// Comment leader of the config format.
    pub comment: &'static str,
    /// Directory of the shipped config, when it differs from the tool id.
    pub config_dir: &'static str,
    /// Where the shipped config takes its rules from.
    pub config_source: &'static str,
    /// Extension of the shipped config.
    pub ext: &'static str,
    /// Text of a config that extends the shipped one; `{base}` stands for the base path.
    pub extends_syntax: &'static str,
    /// File extensions the tool checks.
    pub extensions: &'static [&'static str],
    /// Further files the config needs.
    pub extras: &'static [&'static str],
    /// Language family of the tool.
    pub family: &'static str,
    /// File names the tool reads its config from.
    pub files: &'static [&'static str],
    /// Id of the tool.
    pub id: &'static str,
    /// Position in the order of the init command, or zero for the last.
    pub init_order: u8,
    /// How the config reaches the tool: file, flags or none.
    pub kind: &'static str,
    /// Table of `pyproject.toml` that can hold the config.
    pub pyproject_table: &'static str,
    /// References the config makes to other files.
    pub references: &'static [&'static str],
    /// Config keys that hold the rule settings.
    pub rule_keys: &'static [&'static str],
    /// Whether several tools share the config.
    pub shared: bool,
    /// Text of the shipped config.
    pub shipped: &'static str,
    /// Whether dx ships a config for the tool.
    pub ships_config: bool,
    /// Whether the native config is staged next to the shipped one.
    pub stage_native: bool,
    /// File name suffixes that count as a config of the tool.
    pub suffixes: &'static [&'static str],
    /// File extensions that can carry suppression comments.
    pub suppression_extensions: &'static [&'static str],
    /// Names of the suppression comments the tool honors.
    pub suppressions: &'static [&'static str],
}
"""

def _str(value):
    return json.encode(value)

def _strs(values):
    return values

def _array_lines(items):
    if any([len(item) > 10 for item in items]):
        return ["            %s,\n" % item for item in items]
    lines = []
    line = ""
    for item in items:
        if line and len(line) + len(item) + 2 > 100:
            lines.append(line + "\n")
            line = ""
        line = line + " " + item + "," if line else "            " + item + ","
    return lines + [line + "\n"]

def _field(name, value):
    if type(value) == "list":
        line = "        %s: &[%s],\n" % (name, ", ".join([_str(item) for item in value]))
        if len(line) <= 101:
            return line
        return "        %s: &[\n%s        ],\n" % (name, "".join(_array_lines([_str(item) for item in value])))
    line = "        %s: %s,\n" % (name, value)
    if len(line) <= 101 or value.startswith('"'):
        return line
    return "        %s:\n            %s,\n" % (name, value)

def _bool(value):
    return "true" if value else "false"

def configs_prefix(workspace_root, package):
    """Returns the path from a generated file in package to the shipped configs, in any repo."""
    depth = 3 + len(package.split("/")) + (len(workspace_root.split("/")) if workspace_root else 0)
    root = workspace_root + "/" if workspace_root else ""
    return "../" * depth + root + "core/quality/configs/"

def _shipped(tool, prefix):
    config = tool.config
    ext = config.ext
    if not ext and config.kind == "flags":
        ext = "txt"
    if not ext:
        return '""'
    path = "%s%s/config.%s" % (prefix, config.config_dir or tool.id, ext)
    return 'include_str!("%s")' % path

def _config_row(tool, prefix):
    config = tool.config
    fields = [
        ("id", _str(tool.id)),
        ("suffixes", _strs(config.suffixes)),
        ("files", _strs(config.files)),
        ("ext", _str(config.ext)),
        ("extends_syntax", _str(config.extends_syntax)),
        ("shared", _bool(config.shared)),
        ("config_dir", _str(config.config_dir)),
        ("comment", _str(config.comment)),
        ("pyproject_table", _str(config.pyproject_table)),
        ("extras", _strs(config.extras)),
        ("references", _strs(config.references)),
        ("kind", _str(config.kind)),
        ("ships_config", _bool(config.ships_config)),
        ("binds_base", _bool(config.binds_base)),
        ("stage_native", _bool(config.stage_native)),
        ("config_source", _str(config.config_source)),
        ("family", _str(config.family)),
        ("extensions", _strs(config.extensions)),
        ("init_order", str(config.init_order)),
        ("rule_keys", _strs(config.rule_keys)),
        ("shipped", _shipped(tool, prefix)),
        ("suppressions", _strs(config.suppressions)),
        ("suppression_extensions", _strs(config.suppression_extensions)),
    ]
    return "    ToolConfig {\n" + "".join([_field(name, value) for name, value in sorted(fields)]) + "    },\n"

def config_rust(prefix):
    """Returns the full text of the generated dx tool-config table."""
    tools = sorted([tool for tool in TOOLS if tool.config.kind != "none"], key = lambda tool: (tool.config.init_order == 0, tool.config.init_order, tool.id))
    return _CONFIG_HEADER + "".join([_config_row(tool, prefix) for tool in tools]) + "];\n" + _CONFIG_STRUCT

def config_tools_gen(name, out, visibility):
    """Declares the generated dx tool-config table as a build output."""
    write_file(
        name = name,
        out = out,
        content = config_rust(configs_prefix(Label("//:BUILD.bazel").workspace_root, native.package_name())).splitlines() + [""],
        visibility = visibility,
    )

_SEVERITY_HEADER = """// Generated from core/quality/tools.bzl.

/// Per-tool severity maps declared in the tool registry, keyed by tool id.
pub const TOOL_SEVERITIES: &[(&str, crate::severity::ToolSeverityMap)] = &[
"""

def severity_rust():
    """Returns the full text of the generated severity table."""
    out = _SEVERITY_HEADER
    mapped = [tool for tool in TOOLS if _has_map(tool.severity)]
    if not mapped:
        return out.rstrip("\n") + "];\n"
    for tool in sorted(TOOLS, key = lambda tool: tool.id):
        severity = tool.severity
        if not _has_map(severity):
            continue
        out += "    (\n        %s,\n        crate::severity::ToolSeverityMap {\n            default: %s,\n            floor: %s,\n" % (_str(tool.id), _optional_level(severity.default), _optional_level(severity.floor))
        if not severity.categories:
            out += "            categories: &[],\n        },\n    ),\n"
            continue
        keys = sorted(severity.categories.keys())
        if len(keys) == 1:
            out += "            categories: &[(%s, %s)],\n        },\n    ),\n" % (_str(keys[0]), _level(severity.categories[keys[0]]))
            continue
        out += "            categories: &[\n"
        for key in keys:
            pair = "%s, %s" % (_str(key), _level(severity.categories[key]))
            if len(pair) > 60:
                out += "                (\n                    %s,\n                ),\n" % pair.replace(", crate::", ",\n                    crate::")
            else:
                out += "                (%s),\n" % pair
        out += "            ],\n        },\n    ),\n"
    return out + "];\n"

def _has_map(severity):
    return severity.default != None or severity.floor != None or bool(severity.categories)

def _optional_level(level):
    return "None" if level == None else "Some(%s)" % _level(level)

def _level(level):
    return {"error": "crate::ToolSeverity::Error", "info": "crate::ToolSeverity::Info", "warning": "crate::ToolSeverity::Warning"}[level]

def severity_gen(name, out):
    """Declares the generated severity table as a build output."""
    write_file(
        name = name,
        out = out,
        content = severity_rust().splitlines() + [""],
    )
