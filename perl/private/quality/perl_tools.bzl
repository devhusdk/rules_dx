"""Quality tool rows for the perl family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "perlcritic",
        adapters = {"lint": ["perl"]},
        config = config(suffixes = [".perlcriticrc", "perlcriticrc"], ships_config = True),
        severity = severity(default = "warning", categories = {"guard/": "error"}),
        support = [
            row(
                capability = "lint",
                classes = ["perl"],
                family = "perl",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "perltidy",
        adapters = {"format": ["perl"]},
        config = config(
            suffixes = [".perltidyrc", "perltidyrc"],
            files = [".perltidyrc"],
            ext = "perltidyrc",
            comment = "#",
            ships_config = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["perl"],
                family = "perl",
                fix = "supported",
            ),
        ],
    ),
]
