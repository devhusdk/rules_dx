"""Quality tool rows for the typst family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "row", "severity", "tool", "unguarded")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "tinymist",
        suppressions = NO_MARKERS,
        adapters = {"lint": ["typst"]},
        config = config(kind = "none", ships_config = True),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["typst"],
                family = "typst",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "typstyle",
        suppressions = unguarded(["@typstyle off"], LAYOUT_ONLY),
        adapters = {"format": ["typst"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["typst"],
                family = "typst",
                fix = "supported",
            ),
        ],
    ),
]
