"""Quality tool rows for the cloudformation family."""

load("//core/quality:tool_defs.bzl", "config", "row", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "cfn_lint",
        suppressions = unguarded(["ignore_checks"], "The marker is a Metadata key of the template, not a comment."),
        adapters = {"lint": ["cloudformation"]},
        config = config(
            suffixes = [".cfnlintrc", ".yaml", ".yml"],
            files = [".cfnlintrc", ".cfnlintrc.yaml", ".cfnlintrc.yml"],
            ext = "yaml",
            comment = "#",
            ships_config = True,
            nearest = True,
        ),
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
