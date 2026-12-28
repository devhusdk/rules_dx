"""Quality tool rows for the swift family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "ignore", "markers", "own_guard", "row", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "swiftc",
        suppressions = NO_MARKERS,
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
        suppressions = unguarded(["swift-format-ignore"], LAYOUT_ONLY),
        adapters = {"format": ["swift"]},
        config = config(
            suffixes = [".swift-format", ".json"],
            files = [".swift-format"],
            ext = "json",
            ships_config = True,
        ),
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
        suppressions = markers([ignore(["swift-format-ignore"], [".swift"])]),
        adapters = {"lint": ["swift"]},
        config = config(
            suffixes = [".swift-format", ".json"],
            files = [".swift-format"],
            ext = "json",
            ships_config = True,
        ),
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
        suppressions = own_guard("blanket_disable_command"),
        adapters = {"lint": ["swift"]},
        concerns = {"lint": "likely_bugs"},
        config = config(suffixes = [".yml"], ships_config = True, unread = [".swiftlint.yml"]),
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
