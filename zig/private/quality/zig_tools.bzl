"""Quality tool rows for the zig family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "own_guard", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "zig",
        suppressions = NO_MARKERS,
        adapters = {"typecheck": ["zig"]},
        severity = severity(default = "error"),
        support = [
            row(
                capability = "typecheck",
                classes = ["zig"],
                context = "target_coupled",
                family = "zig",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "zig_ast_check",
        suppressions = own_guard("ZIG_GUARD"),
        adapters = {"lint": ["zig"]},
        severity = severity(default = "error"),
        support = [
            row(
                capability = "lint",
                classes = ["zig"],
                family = "zig",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "zig_fmt",
        suppressions = unguarded(["zig fmt: off"], LAYOUT_ONLY),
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
            ),
        ],
    ),
]
