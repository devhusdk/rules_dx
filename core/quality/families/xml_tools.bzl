"""Quality tool rows for the xml family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "row", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "xml_check",
        suppressions = NO_MARKERS,
        adapters = {"lint": ["xml"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "lint",
                classes = ["xml"],
                family = "xml",
                fix = "check_only",
            ),
        ],
    ),
]
