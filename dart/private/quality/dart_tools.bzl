"""Quality tool rows for the dart family."""

load("//core/quality:tool_defs.bzl", "config", "row", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "dart",
        adapters = {
            "format": ["dart"],
            "lint": ["dart"],
            "typecheck": ["dart"],
        },
        config = config(
            suffixes = [".yaml"],
            files = ["analysis_options.yaml"],
            ext = "yaml",
            extends_syntax = "include: {base}\n",
            comment = "#",
            init_order = 5,
            family = "dart",
            ships_config = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["dart"],
                context = "target_coupled",
                family = "dart",
                fix = "check_only",
            ),
            row(
                capability = "format",
                classes = ["dart"],
                context = "target_coupled",
                family = "dart",
                fix = "supported",
            ),
            row(
                capability = "typecheck",
                classes = ["dart"],
                context = "target_coupled",
                family = "dart",
                fix = "check_only",
            ),
        ],
    ),
]
