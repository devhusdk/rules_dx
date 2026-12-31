"""Quality tool rows for the powershell family."""

load("//core/quality:tool_defs.bzl", "config", "own_guard", "row", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "psscriptanalyzer",
        suppressions = own_guard("PSSA_GUARD"),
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
            nearest = True,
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
