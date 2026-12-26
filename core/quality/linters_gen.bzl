"""Renders the linters of the tool registry and the config flags as data for tests."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load(":tools.bzl", "TOOLS")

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

def linters_gen(name, out):
    """Declares linters() as JSON."""
    write_file(
        name = name,
        out = out,
        content = [json.encode(linters()), ""],
        testonly = True,
    )
