"""Quality tool rows for the haskell family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "NO_MARKERS", "config", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "ghc",
        suppressions = markers([" -Wno-", " -Wwarn", " -fno-warn-", "OPTIONS_GHC -w "], [".hs"]),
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
        suppressions = markers(["HLINT ignore", "HLint: ignore"], [".hs"]),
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
                off = "It looks at one target at a time, so it reports every export of a library (#20738).",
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
