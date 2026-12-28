"""Quality tool rows for the latex family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "ignore", "markers", "row", "severity", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "chktex",
        suppressions = markers([ignore(["% chktex", "%chktex"], [".cls", ".sty", ".tex"])]),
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
        suppressions = NO_MARKERS,
        adapters = {"format": ["latex"]},
        config = config(
            suffixes = [".yaml", ".yml"],
            files = ["localSettings.yaml", "latexindent.yaml", ".localSettings.yaml", ".latexindent.yaml"],
            ships_config = True,
            binds_base = False,
        ),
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
