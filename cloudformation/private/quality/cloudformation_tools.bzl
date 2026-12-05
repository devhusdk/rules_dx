"""Quality tool rows for the cloudformation family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

TOOLS = [
    tool(
        id = "cfn_lint",
        severity = severity(floor = "warning"),
        adapters = {"lint": ["cloudformation"]},
        config = config(suffixes = [".cfnlintrc", ".yaml", ".yml"], ships_config = True),
        support = [
            row(
                capability = "lint",
                classes = ["cloudformation"],
                family = "cloudformation",
                fix = "check_only",
            ),
        ],
    ),
]
