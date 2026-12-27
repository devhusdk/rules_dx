"""Quality tool rows for the terraform family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "markers", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "terraform",
        suppressions = NO_MARKERS,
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
                off = "It stops on a module whose providers or local modules the target does not name (#20803).",
                context = "target_coupled",
                family = "terraform",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "tflint",
        suppressions = markers(["tflint-ignore"], [".tf", ".tfvars"]),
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
