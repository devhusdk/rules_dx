"""Quality tool rows for the bicep family."""

load("//core/quality:tool_defs.bzl", "config", "ignore", "markers", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "bicep",
        suppressions = markers([
            ignore(
                ["#disable-next-line"],
                [".bicep", ".bicepparam"],
                reason = "[^/\\n]*/[/*]",
                template = "#disable-next-line {rules} // {reason}",
            ),
            ignore(
                ["#disable-diagnostics"],
                [".bicep", ".bicepparam"],
                reason = "[^/\\n]*/[/*]",
                template = "#disable-diagnostics {rules} // {reason}",
            ),
        ]),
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
