"""Quality tool rows for the haskell family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "ghc",
        adapters = {"typecheck": ["haskell"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["haskell"],
                context = "target_coupled",
                family = "haskell",
                fix = "check_only",
                platforms = LANGS["haskell"]["platforms"],
                unsupported = LANGS["haskell"]["unsupported"],
            ),
        ],
    ),
    tool(
        id = "hlint",
        severity = severity(categories = {"Avoid restricted": "error"}, floor = "info"),
        adapters = {"lint": ["haskell"]},
        config = config(
            suffixes = [".yaml"],
            files = [".hlint.yaml"],
            ext = "yaml",
            comment = "#",
            init_order = 7,
            family = "haskell",
            ships_config = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["haskell"],
                family = "haskell",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "ormolu",
        adapters = {"format": ["haskell"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["haskell"],
                family = "haskell",
                fix = "supported",
                state = "qualified",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "weeder",
        adapters = {"lint": ["haskell"]},
        concerns = {"lint": "unused_code"},
        support = [
            row(
                capability = "lint",
                classes = ["haskell"],
                context = "target_coupled",
                family = "haskell",
                fix = "check_only",
                platforms = LANGS["haskell"]["platforms"],
                transport = "single",
                unsupported = LANGS["haskell"]["unsupported"],
            ),
        ],
    ),
]
