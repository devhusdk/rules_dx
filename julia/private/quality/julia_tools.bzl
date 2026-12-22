"""Quality tool rows for the julia family."""

load("//core/modules:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "config", "row", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "jet",
        adapters = {"typecheck": ["julia"]},
    ),
    tool(
        id = "julia_format",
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
                unsupported = LANGS["julia"]["unsupported"],
            ),
        ],
    ),
    tool(
        id = "julialint",
        adapters = {"lint": ["julia"]},
        config = config(suffixes = [".toml"], ships_config = True),
        support = [
            row(
                capability = "lint",
                classes = ["julia"],
                family = "julia",
                fix = "check_only",
                platforms = LANGS["julia"]["platforms"],
                transport = "single",
                unsupported = LANGS["julia"]["unsupported"],
            ),
        ],
    ),
]
