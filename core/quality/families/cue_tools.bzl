"""Quality tool rows for the cue family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "row", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "cue",
        suppressions = NO_MARKERS,
        adapters = {
            "format": ["cue"],
            "typecheck": ["cue"],
        },
        support = [
            row(
                capability = "format",
                classes = ["cue"],
                family = "cue",
                fix = "supported",
                state = "qualified",
            ),
            row(
                capability = "typecheck",
                classes = ["cue"],
                context = "target_coupled",
                family = "cue",
                fix = "check_only",
                state = "qualified",
            ),
        ],
    ),
]
