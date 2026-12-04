"""Quality tool rows for the latex family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "chktex",
        adapters = {"lint": ["latex"]},
        config = config(kind = "none", ships_config = True),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["latex"],
                family = "latex",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "latexindent",
        adapters = {"format": ["latex"]},
        config = config(suffixes = [".yaml", ".yml"], ships_config = True, binds_base = False),
        support = [
            row(
                capability = "format",
                classes = ["latex"],
                family = "latex",
                fix = "supported",
                transport = "single",
            ),
        ],
    ),
]
