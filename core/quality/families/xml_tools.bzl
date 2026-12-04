"""Quality tool rows for the xml family."""

load("//core/quality:tool_defs.bzl", "config", "row", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "xml_check",
        adapters = {"lint": ["xml"]},
        config = config(kind = "none", tier_active = True),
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
