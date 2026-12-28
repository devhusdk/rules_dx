"""Quality tool rows for the haskell family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "ignore", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "ghc",
        suppressions = markers([
            ignore([" -Wno-", " -Wwarn=", " -fno-warn-"], [".hs"], reason = "[\\w-]", template = "-- {reason}\n{-# OPTIONS_GHC -Wno-{rules} #-}", beside = "around"),
            ignore([" -Wwarn", "OPTIONS_GHC -w "], [".hs"], pattern = " +-Wwarn(?:[^=]|$)| +-Wno-(?:all|default|error|everything|extra)(?:[^\\w=-]|$)|OPTIONS_GHC +-w "),
        ]),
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
        suppressions = markers([
            ignore(["HLINT ignore"], [".hs"], reason = "[^\"}]*\"[^\"]+\"", template = "-- {reason}\n{- HLINT ignore \"{rules}\" -}", beside = "around"),
            ignore(["HLint: ignore"], [".hs"], reason = "[ \\t]+[^\" \\t][^\"]*\"", template = "-- {reason}\n{-# ANN module \"HLint: ignore {rules}\" #-}", beside = "around"),
        ]),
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
        suppressions = unguarded(["ORMOLU_DISABLE"], LAYOUT_ONLY),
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
        suppressions = NO_MARKERS,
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
