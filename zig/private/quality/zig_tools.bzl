"""Quality tool rows for the zig family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "zig",
        adapters = {"typecheck": ["zig"]},
        severity = severity(default = "error"),
    ),
    tool(
        id = "zig_ast_check",
        adapters = {"lint": ["zig"]},
        severity = severity(default = "error"),
    ),
    tool(
        id = "zig_fmt",
        adapters = {"format": ["zig"]},
        config = config(kind = "none", ships_config = True),
        severity = severity(default = "error"),
        support = [
            row(
                capability = "format",
                classes = ["zig"],
                context = "target_coupled",
                family = "zig",
                fix = "supported",
                transport = "single",
                unsupported = {
                },
            ),
        ],
    ),
]
