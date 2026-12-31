"""Quality tool rows for the terraform family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "RULE_NAME", "config", "ignore", "markers", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "terraform",
        suppressions = NO_MARKERS,
        adapters = {
            "format": ["terraform"],
            "typecheck": ["terraform"],
        },
        severity = severity(categories = {"not-checked": "info"}),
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
                state = "qualified",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "tflint",
        suppressions = markers([
            ignore(
                ["tflint-ignore"],
                [".tf", ".tfvars"],
                pattern = "tflint-ignore-file:",
                reason = "\\s*" + RULE_NAME + "(\\s*,\\s*" + RULE_NAME + ")*\\s*(#|//)",
                template = "# tflint-ignore-file: {rules} # {reason}",
            ),
            ignore(
                ["tflint-ignore"],
                [".tf", ".tfvars"],
                pattern = "tflint-ignore:",
                reason = "\\s*" + RULE_NAME + "(\\s*,\\s*" + RULE_NAME + ")*\\s*(#|//)",
                template = "# tflint-ignore: {rules} # {reason}",
            ),
        ]),
        adapters = {"lint": ["terraform"]},
        config = config(suffixes = [".hcl", ".json"], files = [".tflint.hcl", ".tflint.json"], ext = "hcl", comment = "#", ships_config = True, nearest = True),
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
