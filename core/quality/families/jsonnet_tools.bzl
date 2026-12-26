"""Quality tool rows for the jsonnet family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "row", "severity", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "jsonnet_lint",
        suppressions = NO_MARKERS,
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
        suppressions = NO_MARKERS,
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
