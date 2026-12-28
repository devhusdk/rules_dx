"""Quality tool rows for the bicep family."""

load("//core/quality:tool_defs.bzl", "config", "ignore", "markers", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "bicep",
        suppressions = markers([ignore(["#disable-next-line", "#disable-diagnostics"], [".bicep", ".bicepparam"])]),
        severity = severity(floor = "info"),
        adapters = {
            "format": ["bicep"],
            "lint": ["bicep"],
        },
        config = config(suffixes = ["bicepconfig.json"], files = ["bicepconfig.json"], ships_config = True, stage_native = True, nearest = True),
        support = [
            row(
                capability = "format",
                classes = ["bicep"],
                family = "bicep",
                fix = "supported",
                transport = "single",
            ),
            row(
                capability = "lint",
                classes = ["bicep"],
                context = "target_coupled",
                family = "bicep",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
]
