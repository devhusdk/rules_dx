"""Quality tool rows for the terraform family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "terraform",
        adapters = {
            "format": ["terraform"],
            "typecheck": ["terraform"],
        },
        support = [
            row(
                capability = "format",
                classes = ["terraform"],
                family = "terraform",
                fix = "supported",
                state = "qualified",
                transport = "single",
            ),
            row(
                capability = "typecheck",
                classes = ["terraform"],
                context = "target_coupled",
                family = "terraform",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "tflint",
        adapters = {"lint": ["terraform"]},
        config = config(suffixes = [".hcl"], ships_config = True),
        severity = severity(default = "warning", categories = {
            "terraform_module_pinned_source": "error",
            "terraform_required_providers": "error",
            "terraform_required_version": "error",
            "tflint-diagnostic": "error",
        }),
        support = [
            row(
                capability = "lint",
                classes = ["terraform"],
                family = "terraform",
                fix = "check_only",
            ),
        ],
    ),
]
