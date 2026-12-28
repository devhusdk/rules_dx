"""Quality tool rows for the julia family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "row", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "jet",
        suppressions = NO_MARKERS,
        adapters = {"typecheck": ["julia"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["julia"],
                context = "target_coupled",
                family = "julia",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "julia_format",
        suppressions = unguarded(["format: off"], LAYOUT_ONLY),
        adapters = {"format": ["julia"]},
        support = [
            row(
                capability = "format",
                classes = ["julia"],
                context = "target_coupled",
                family = "julia",
                fix = "supported",
                platforms = LANGS["julia"]["platforms"],
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "julialint",
        suppressions = NO_MARKERS,
        adapters = {"lint": ["julia"]},
        config = config(
            suffixes = [".toml"],
            files = ["JuliaLint.toml"],
            ext = "toml",
            comment = "#",
            ships_config = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["julia"],
                family = "julia",
                fix = "check_only",
                platforms = LANGS["julia"]["platforms"],
                transport = "single",
            ),
        ],
    ),
]
