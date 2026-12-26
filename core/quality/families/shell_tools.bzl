"""Quality tool rows for the shell family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "shellcheck",
        adapters = {"lint": ["shell"]},
        config = config(suffixes = [".shellcheckrc", "shellcheckrc"], files = [".shellcheckrc"], ships_config = True),
        severity = severity(default = "warning", categories = {"not-a-shell-script": "info"}),
        support = [
            row(
                capability = "lint",
                classes = ["shell"],
                family = "shell",
                fix = "check_only",
                state = "qualified",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "shfmt",
        adapters = {"format": ["shell"]},
        config = config(
            suffixes = [".editorconfig"],
            files = [".editorconfig"],
            ext = "editorconfig",
            comment = "#",
            ships_config = True,
        ),
        severity = severity(categories = {"not-a-shell-script": "info"}),
        support = [
            row(
                capability = "format",
                classes = ["shell"],
                family = "shell",
                fix = "supported",
                state = "qualified",
                transport = "single",
            ),
        ],
    ),
]
