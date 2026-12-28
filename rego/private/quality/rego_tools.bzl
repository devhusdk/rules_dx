"""Quality tool rows for the rego family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "ignore", "markers", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "opa",
        suppressions = NO_MARKERS,
        adapters = {
            "format": ["rego"],
            "typecheck": ["rego"],
        },
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["rego"],
                family = "rego",
                fix = "supported",
                state = "qualified",
                transport = "single",
            ),
            row(
                capability = "typecheck",
                classes = ["rego"],
                context = "target_coupled",
                family = "rego",
                fix = "check_only",
                state = "qualified",
            ),
        ],
    ),
    tool(
        id = "regal",
        suppressions = markers([ignore(["regal ignore:"], [".rego"], reason = "[ \\t]*[\\w-]+(?:[ \\t]*,[ \\t]*[\\w-]+)*\\s*$", template = "# {reason}\n# regal ignore:{rules}", beside = "above")]),
        adapters = {"lint": ["rego"]},
        config = config(suffixes = [".yaml", ".yml"], files = [".regal/config.yaml"], ships_config = True, stage_native = True),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["rego"],
                family = "rego",
                fix = "check_only",
                state = "qualified",
            ),
        ],
    ),
]
