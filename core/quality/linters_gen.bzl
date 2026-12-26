"""Renders the linters of the tool registry and the config flags, and the file classes they check, as data for tests."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load(":adapters.bzl", "REAL_ADAPTERS")
load(":taxonomy.bzl", "LANG_JSON_FAMILIES")
load(":tools.bzl", "TOOLS")
load(":workspace_repo.bzl", "flag_tools")

visibility(["//tools/testing/consumer"])

_FLAG_PREFIX = "tool_"

def _is_linter(tool):
    return _FLAG_PREFIX + tool.id in TOOL_DEFAULTS or [c for c in tool.adapters if c != "typecheck"]

def linters():
    """Returns {name: default label or ""} of every tool that is no plain compiler: one that formats or lints, or that a //config flag selects."""
    named = {tool.id: TOOL_DEFAULTS.get(_FLAG_PREFIX + tool.id, "") for tool in TOOLS if _is_linter(tool)}
    rows = {tool.id: True for tool in TOOLS}
    for flag, label in TOOL_DEFAULTS.items():
        if flag.removeprefix(_FLAG_PREFIX) not in rows:
            named[label.split(":")[-1]] = label
    return named

def _classes(tools):
    return sorted({class_id: True for tool in tools for classes in REAL_ADAPTERS.get(tool, {}).values() for class_id in classes})

def linter_classes():
    """Returns the file classes that each linter of linters() checks and those that the rules of each language hold."""
    checked = {tool.id: _classes([tool.id]) for tool in TOOLS if _is_linter(tool)}
    rows = {tool.id: True for tool in TOOLS}
    for flag, label in TOOL_DEFAULTS.items():
        if flag.removeprefix(_FLAG_PREFIX) not in rows:
            name = label.split(":")[-1]
            checked[name] = _classes(flag_tools(flag) or [name])
    return {"languages": LANG_JSON_FAMILIES, "linters": checked}

def linters_gen(name, out, classes_out, visibility = None):
    """Declares linters() and linter_classes() as JSON."""
    for file, data in {out: linters(), classes_out: linter_classes()}.items():
        write_file(
            name = name if file == out else name + "_classes",
            out = file,
            content = [json.encode(data), ""],
            testonly = True,
            visibility = visibility,
        )
