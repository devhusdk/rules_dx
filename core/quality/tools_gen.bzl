"""Renders the Rust tables generated from tools.bzl: the tool ids and the dx config metadata."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//core/quality/configs/ast_grep:pack.bzl", "GENERATED_CONFIGS")
load(":root_config.bzl", "BASES_DIR", "root_name", "root_text", "shipped_files")
load(":suppression_markers.bzl", "GUARDED_TOOLS", "ignore_pattern", "reason_message", "suppression_message", "suppression_rule", "unparsed_suffixes")
load(":tools.bzl", "TOOLS")

visibility(["//cli/...", "//core/..."])

_HEADER = """// Generated from core/quality/tools.bzl.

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

def tools_support_gen(name, out):
    """Declares the support entries of every tool, keyed by tool id, as JSON."""
    write_file(
        name = name,
        out = out,
        content = [json.encode({tool.id: tool.support for tool in TOOLS}), ""],
        testonly = True,
    )

_CONFIG_HEADER = """// Generated from core/quality/tools.bzl.

pub const TOOL_CONFIGS: &[ToolConfig] = &[
"""

_CONFIG_STRUCT = """
#[derive(Clone, Copy, Debug)]
pub struct ToolConfig {
    pub binds_base: bool,
    pub comment: &'static str,
    pub config_dir: &'static str,
    pub config_source: &'static str,
    pub ext: &'static str,
    pub extensions: &'static [&'static str],
    pub family: &'static str,
    pub files: &'static [&'static str],
    pub id: &'static str,
    pub init_order: u8,
    pub kind: &'static str,
    pub pyproject_table: &'static str,
    pub root_name: &'static str,
    pub root_only: bool,
    pub nearest: bool,
    pub root_text: &'static str,
    pub rule_keys: &'static [&'static str],
    pub shipped: &'static [(&'static str, &'static str)],
    pub ships_config: bool,
    pub stage_native: bool,
    pub suffixes: &'static [&'static str],
    pub unread: &'static [&'static str],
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

def _shipped(tool):
    pairs = [
        "(%s, %s)" % (_str(path.removeprefix(BASES_DIR + "/")), _str(shipped))
        for path, shipped in shipped_files(tool).items()
    ]
    return "&[%s]" % ", ".join(pairs)

def _config_row(tool):
    config = tool.config
    fields = [
        ("id", _str(tool.id)),
        ("suffixes", _strs(config.suffixes)),
        ("files", _strs(config.files)),
        ("ext", _str(config.ext)),
        ("config_dir", _str(config.config_dir)),
        ("comment", _str(config.comment)),
        ("pyproject_table", _str(config.pyproject_table)),
        ("kind", _str(config.kind)),
        ("ships_config", _bool(config.ships_config)),
        ("binds_base", _bool(config.binds_base)),
        ("stage_native", _bool(config.stage_native)),
        ("config_source", _str(config.config_source)),
        ("family", _str(config.family)),
        ("extensions", _strs(config.extensions)),
        ("init_order", str(config.init_order)),
        ("root_name", _str(root_name(tool))),
        ("root_only", _bool(config.root_only)),
        ("nearest", _bool(config.nearest)),
        ("root_text", _str(root_text(tool))),
        ("rule_keys", _strs(config.rule_keys)),
        ("shipped", _shipped(tool)),
        ("unread", _strs(config.unread)),
    ]
    return "    ToolConfig {\n" + "".join([_field(name, value) for name, value in sorted(fields)]) + "    },\n"

def _configured_tools():
    return sorted([tool for tool in TOOLS if tool.config.kind != "none"], key = lambda tool: (tool.config.init_order == 0, tool.config.init_order, tool.id))

def config_rust():
    """Returns the full text of the generated dx tool-config table."""
    return _CONFIG_HEADER + "".join([_config_row(tool) for tool in _configured_tools()]) + "];\n" + _CONFIG_STRUCT

def config_tools_gen(name, out, visibility):
    """Declares the generated dx tool-config table as a build output."""
    write_file(
        name = name,
        out = out,
        content = config_rust().splitlines() + [""],
        visibility = visibility,
    )

_SHIPPED_HEADER = """// Generated from core/quality/tools.bzl.

pub const SHIPPED_CONFIGS: &[(&str, &str)] = &[
"""

def shipped_configs_rust(prefix):
    """Returns the full text of the generated table of shipped config paths and contents."""
    paths = sorted({
        path: None
        for tool in _configured_tools()
        for path in shipped_files(tool).values()
    })
    return _SHIPPED_HEADER + "".join(['    (\n        "%s",\n        %s,\n    ),\n' % (path, _contents(prefix, path)) for path in paths]) + "];\n"

def _contents(prefix, path):
    if path in GENERATED_CONFIGS:
        return 'r#"%s"#' % GENERATED_CONFIGS[path]
    return 'include_str!("%s%s")' % (prefix, path)

def shipped_configs_gen(name, out, visibility):
    """Declares the generated table of shipped config contents as a build output."""
    write_file(
        name = name,
        out = out,
        content = shipped_configs_rust(configs_prefix(Label("//:BUILD.bazel").repo_root, native.package_name())).splitlines() + [""],
        visibility = visibility,
    )

_SEVERITY_HEADER = """// Generated from core/quality/tools.bzl.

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

_SUPPRESSION_HEADER = """// Generated from core/quality/tools.bzl.

pub const MARKERS: &[crate::suppression_guard::Markers] = &[
"""

_BESIDES = {
    "": "crate::suppression_guard::Beside::Never",
    "above": "crate::suppression_guard::Beside::Above",
    "around": "crate::suppression_guard::Beside::Around",
}

def _suppression_form(tool, form):
    unparsed = unparsed_suffixes(form.suffixes)
    fields = [
        ("beside", _BESIDES[form.beside]),
        ("enforced", _bool(form.enforced_by)),
        ("parsed", [suffix for suffix in form.suffixes if suffix not in unparsed]),
        ("pattern", _str(ignore_pattern(form))),
        ("reason", _str(form.reason)),
        ("reasonless", _str(reason_message(tool, form) if form.reason else "")),
        ("unparsed", unparsed),
    ]
    return "crate::suppression_guard::Form {\n" + "".join([_field(name, value) for name, value in fields]) + "    }"

def _suppression_row(tool):
    fields = [
        ("message", _str(suppression_message(tool))),
        ("rule", _str(suppression_rule(tool))),
    ]
    forms = ", ".join([_suppression_form(tool, form) for form in tool.suppressions.ignores])
    return "    crate::suppression_guard::Markers {\n        forms: &[" + forms + "],\n" + "".join([_field(name, value) for name, value in fields]) + "    },\n"

def suppression_guard_gen(name, out):
    """Declares the generated table of the suppression markers as a build output."""
    rows = [_suppression_row(tool) for tool in GUARDED_TOOLS]
    write_file(
        name = name,
        out = out,
        content = (_SUPPRESSION_HEADER + "".join(rows) + "];").splitlines() + [""],
    )

_FORMS_HEADER = """// Generated from core/quality/tools.bzl.

const ROWS: &[Row] = &[
"""

_PLACES = {"line_above": "Place::LineAbove", "line_end": "Place::LineEnd"}

def _form_row(tool, form):
    fields = [
        ("accepts_errors", _bool(not form.never_errors)),
        ("never", form.never),
        ("place", _PLACES[form.place]),
        ("separator", _str(form.separator or ", ")),
        ("template", _str(form.template)),
        ("tool", _str(tool.id)),
    ]
    return "    Row {\n" + "".join([_field(name, value) for name, value in fields]) + "    },\n"

def ignore_forms_gen(name, out):
    """Declares the generated table of the ignores that dx check --accept-existing writes as a build output."""
    rows = [_form_row(tool, form) for tool in TOOLS for form in tool.suppressions.accepts + tool.suppressions.ignores if form.place]
    write_file(
        name = name,
        out = out,
        content = (_FORMS_HEADER + "".join(rows) + "];").splitlines() + [""],
    )
