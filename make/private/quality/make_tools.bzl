"""Quality tool rows for the make family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "row", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "checkmake",
        suppressions = NO_MARKERS,
        adapters = {"lint": ["make"]},
        config = config(
            suffixes = [".ini"],
            files = ["checkmake.ini"],
            ext = "ini",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["make"],
                family = "make",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "mbake",
        suppressions = unguarded(["bake-format off"], LAYOUT_ONLY),
        adapters = {"format": ["make"]},
        config = config(
            suffixes = [".bake.toml", ".toml"],
            files = [".bake.toml"],
            ext = "toml",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["make"],
                family = "make",
                fix = "supported",
            ),
        ],
    ),
]
