"""Quality tool rows for the jsonnet family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "jsonnet_lint",
        adapters = {"lint": ["jsonnet"]},
        config = config(kind = "none", ships_config = True),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["jsonnet"],
                family = "jsonnet",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "jsonnetfmt",
        adapters = {"format": ["jsonnet"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["jsonnet"],
                family = "jsonnet",
                fix = "supported",
                state = "qualified",
            ),
        ],
    ),
]
