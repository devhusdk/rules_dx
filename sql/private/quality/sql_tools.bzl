"""Quality tool rows for the sql family."""

load("//core/quality:tool_defs.bzl", "config", "own_guard", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "sqlfluff",
        suppressions = own_guard("disable_noqa"),
        adapters = {
            "format": ["sql"],
            "lint": ["sql"],
        },
        config = config(
            suffixes = [".sqlfluff", ".cfg", ".ini"],
            files = [".sqlfluff"],
            ext = "cfg",
            ships_config = True,
            nearest = True,
        ),
        severity = severity(
            default = "warning",
            categories = {
                "AM": "error",
                "LXR": "error",
                "PRS": "error",
                "RF": "error",
                "ST": "error",
                "TMP": "error",
            },
        ),
        support = [
            row(
                capability = "format",
                classes = ["sql"],
                family = "sql",
                fix = "supported",
            ),
            row(
                capability = "lint",
                classes = ["sql"],
                family = "sql",
                fix = "check_only",
            ),
        ],
    ),
]
