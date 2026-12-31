"""Quality tool rows for the shell family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "RULE_NAME", "config", "ignore", "markers", "row", "severity", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "shellcheck",
        suppressions = markers([
            ignore(
                ["shellcheck disable"],
                [".bash", ".bats", ".sh"],
                pattern = "shellcheck\\s(([^\\s#]\\S*)?\\s)*disable=",
                reason = "\"?" + RULE_NAME + "(\\s*,\\s*" + RULE_NAME + ")*\"?((\\s+[^\\s#]\\S*)*\\s+)?#",
                template = "# shellcheck disable={rules} # {reason}",
            ),
        ]),
        adapters = {"lint": ["shell"]},
        config = config(
            suffixes = [".shellcheckrc", "shellcheckrc"],
            files = [".shellcheckrc"],
            ext = "shellcheckrc",
            comment = "#",
            ships_config = True,
            nearest = True,
        ),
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
        suppressions = NO_MARKERS,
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
