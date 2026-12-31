"""Quality tool rows for the perl family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "config", "own_guard", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "perlc",
        suppressions = unguarded(["no warnings"], "perlcritic reports it as TestingAndDebugging::ProhibitNoWarnings."),
        adapters = {"typecheck": ["perl"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["perl"],
                context = "target_coupled",
                family = "perl",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "perlcritic",
        suppressions = own_guard("perl_guard"),
        adapters = {"lint": ["perl"]},
        config = config(
            suffixes = [".perlcriticrc", "perlcriticrc"],
            files = [".perlcriticrc"],
            ext = "perlcriticrc",
            comment = "#",
            ships_config = True,
            nearest = True,
        ),
        severity = severity(default = "warning", categories = {"guard/": "error"}),
        support = [
            row(
                capability = "lint",
                classes = ["perl"],
                family = "perl",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "perltidy",
        suppressions = unguarded(["#<<<"], LAYOUT_ONLY),
        adapters = {"format": ["perl"]},
        config = config(
            suffixes = [".perltidyrc", "perltidyrc"],
            files = [".perltidyrc"],
            ext = "perltidyrc",
            comment = "#",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["perl"],
                family = "perl",
                fix = "supported",
            ),
        ],
    ),
]
