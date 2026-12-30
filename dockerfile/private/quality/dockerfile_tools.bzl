"""Quality tool rows for the dockerfile family."""

load("//core/quality:tool_defs.bzl", "config", "own_guard", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "hadolint",
        suppressions = own_guard("guard/reasonless_ignore"),
        adapters = {"lint": ["dockerfile"]},
        config = config(
            suffixes = [".yaml", ".yml"],
            files = [".hadolint.yaml", ".hadolint.yml"],
            ext = "yaml",
            comment = "#",
            ships_config = True,
            nearest = True,
        ),
        severity = severity(default = "warning", categories = {
            "DL1": "error",
            "DL3002": "error",
            "DL3006": "error",
            "DL3007": "error",
            "DL3008": "error",
            "DL3018": "error",
            "DL4006": "error",
            "guard/": "error",
        }),
        support = [
            row(
                capability = "lint",
                classes = ["dockerfile"],
                family = "dockerfile",
                fix = "check_only",
            ),
        ],
    ),
]
