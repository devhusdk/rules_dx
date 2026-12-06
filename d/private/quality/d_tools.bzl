"""Quality tool rows for the d family."""

load("//core/quality:tool_defs.bzl", "config", "row", "tool")

TOOLS = [
    tool(
        id = "dfmt",
        adapters = {"format": ["d"]},
        config = config(
            suffixes = [".editorconfig"],
            files = [".editorconfig"],
            ext = "editorconfig",
            comment = "#",
            ships_config = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["d"],
                family = "d",
                fix = "supported",
                platforms = ["linux_x86_64"],
            ),
        ],
    ),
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
