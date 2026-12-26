"""Quality tool rows for the swift family."""

load("//core/quality:tool_defs.bzl", "config", "row", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "swiftc",
        adapters = {"typecheck": ["swift"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["swift"],
                context = "target_coupled",
                family = "swift",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "swift_format",
        adapters = {"format": ["swift"]},
        config = config(suffixes = [".swift-format", ".json"], ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["swift"],
                context = "target_coupled",
                family = "swift",
                fix = "supported",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "swift_lint",
        adapters = {"lint": ["swift"]},
        config = config(suffixes = [".swift-format", ".json"], ships_config = True),
        support = [
            row(
                capability = "lint",
                classes = ["swift"],
                context = "target_coupled",
                family = "swift",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "swiftlint",
        adapters = {"lint": ["swift"]},
        concerns = {"lint": "likely_bugs"},
        config = config(suffixes = [".yml"], ships_config = True),
        support = [
            row(
                capability = "lint",
                classes = ["swift"],
                family = "swift",
                fix = "check_only",
            ),
        ],
    ),
]
