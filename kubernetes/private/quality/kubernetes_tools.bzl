"""Quality tool rows for the kubernetes family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "helm",
        adapters = {"lint": ["helm"]},
        support = [
            row(
                capability = "lint",
                classes = ["helm"],
                family = "helm",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "kubeconform",
        adapters = {"lint": ["kubernetes"]},
        concerns = {"lint": "schema"},
        config = config(suffixes = [".kubeconform.json"], files = ["kubernetes.kubeconform.json"], ships_config = True, binds_base = False, stage_native = True),
        severity = severity(default = "error"),
        support = [
            row(
                capability = "lint",
                classes = ["kubernetes"],
                family = "kubernetes",
                fix = "check_only",
            ),
        ],
    ),
]
