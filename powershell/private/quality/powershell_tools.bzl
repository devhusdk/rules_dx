"""Quality tool rows for the powershell family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

TOOLS = [
    tool(
        id = "psscriptanalyzer",
        severity = severity(floor = "warning"),
        adapters = {
            "format": ["powershell"],
            "lint": ["powershell"],
        },
        config = config(
            suffixes = [".psd1"],
            files = ["PSScriptAnalyzerSettings.psd1"],
            ext = "psd1",
            comment = "#",
            init_order = 6,
            family = "powershell",
            ships_config = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["powershell"],
                family = "powershell",
                fix = "supported",
            ),
            row(
                capability = "lint",
                classes = ["powershell"],
                family = "powershell",
                fix = "check_only",
            ),
        ],
    ),
]
