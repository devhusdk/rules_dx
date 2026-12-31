"""Quality tool rows for the d family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "ignore", "markers", "row", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "dscanner",
        suppressions = markers([
            ignore(
                ["@(\"nolint("],
                [".d"],
                pattern = "^@\\(.*[\"`]nolint\\s*\\(",
                reason = "[^\"`]*[\"`](\\s*,\\s*[\"`][^\"`]*[\"`])*\\s*,\\s*[\"`](?P<reason>[^\"`]*)[\"`]",
                template = "@(\"nolint({rules})\", \"{reason}\")",
            ),
            ignore(
                ["@nolint("],
                [".d"],
                pattern = "^@nolint\\s*\\(",
                reason = "[^)\\n]*\\)\\s*/[/*]",
                template = "@nolint(\"{rules}\") // {reason}",
            ),
            ignore(
                ["@suppress(dscanner"],
                [".d"],
            ),
        ]),
        adapters = {"lint": ["d"]},
        config = config(
            suffixes = [".ini"],
            files = ["dscanner.ini"],
            ext = "ini",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["d"],
                family = "d",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "ldc",
        suppressions = NO_MARKERS,
        adapters = {"typecheck": ["d"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["d"],
                context = "target_coupled",
                family = "d",
                fix = "check_only",
            ),
        ],
    ),
]
