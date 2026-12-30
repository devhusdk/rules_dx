"""Quality tool rows for the yaml family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "config", "ignore", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "yamlfmt",
        suppressions = unguarded(["!yamlfmt!:ignore"], LAYOUT_ONLY),
        adapters = {"format": ["ansible", "github_workflow", "kubernetes", "yaml"]},
        config = config(
            suffixes = [".yaml", ".yml", ".yamlfmt"],
            files = [".yamlfmt", "yamlfmt.yml", "yamlfmt.yaml", ".yamlfmt.yaml", ".yamlfmt.yml"],
            ext = "yaml",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["yaml"],
                family = "yaml",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["github_workflow"],
                family = "core",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["ansible"],
                family = "ansible",
                fix = "supported",
            ),
            row(
                capability = "format",
                classes = ["kubernetes"],
                family = "kubernetes",
                fix = "supported",
            ),
        ],
    ),
    tool(
        id = "yamllint",
        suppressions = markers([ignore(["yamllint disable"], [".yaml", ".yml"], reason = "(?:-line)?(?: +rule:[\\w-]+)+\\s*$", template = "# {reason}\n# yamllint disable-line rule:{rules}", beside = "above")]),
        adapters = {"lint": ["yaml"]},
        config = config(
            suffixes = [".yaml", ".yml", ".yamllint"],
            files = [".yamllint", ".yamllint.yaml", ".yamllint.yml"],
            ext = "yaml",
            ships_config = True,
            nearest = True,
            rule_keys = ["rules"],
        ),
        severity = severity(
            default = "warning",
            categories = {
                "anchors": "error",
                "key-duplicates": "error",
                "syntax": "error",
            },
        ),
        support = [
            row(
                capability = "lint",
                classes = ["yaml"],
                family = "yaml",
                fix = "check_only",
            ),
        ],
    ),
]
