"""Quality tool rows for the d family."""

load("//core/quality:tool_defs.bzl", "config", "row", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "dscanner",
        adapters = {"lint": ["d"]},
        config = config(
            suffixes = [".ini"],
            files = ["dscanner.ini"],
            ext = "ini",
            ships_config = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["d"],
                family = "d",
                fix = "check_only",
                platforms = ["linux_x86_64"],
            ),
        ],
    ),
    tool(
        id = "ldc",
        adapters = {"typecheck": ["d"]},
    ),
]
