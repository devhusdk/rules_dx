"""Quality tool rows for the go family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "own_guard", "row", "severity", "tool")

visibility(["//tools/quality"])

_LINT_IGNORE = own_guard("lintdirective", template = "//lint:ignore {rules} {reason}", place = "line_above", separator = ",", never = ["typecheck"])

TOOLS = [
    tool(
        id = "errcheck",
        suppressions = _LINT_IGNORE,
        adapters = {"lint": ["go"]},
        concerns = {"lint": "unchecked_errors"},
        config = config(suffixes = [".txt"], ships_config = True),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["go"],
                context = "target_coupled",
                family = "go",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "gofumpt",
        suppressions = NO_MARKERS,
        adapters = {"format": ["go"]},
        config = config(kind = "none", ships_config = True),
        support = [
            row(
                capability = "format",
                classes = ["go"],
                family = "go",
                fix = "supported",
                state = "qualified",
            ),
        ],
    ),
    tool(
        id = "gotype",
        suppressions = NO_MARKERS,
        adapters = {"typecheck": ["go"]},
        severity = severity(default = "error"),
        support = [
            row(
                capability = "typecheck",
                classes = ["go"],
                context = "target_coupled",
                family = "go",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "govet",
        suppressions = _LINT_IGNORE,
        adapters = {"lint": ["go"]},
        concerns = {"lint": "vet"},
        config = config(suffixes = [".json"], ships_config = True),
        severity = severity(default = "warning", categories = {"insecuretls": "error"}),
        support = [
            row(
                capability = "lint",
                classes = ["go"],
                context = "target_coupled",
                family = "go",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "modfmt",
        suppressions = NO_MARKERS,
        adapters = {"format": ["go_module"]},
        support = [
            row(
                capability = "format",
                classes = ["go_module"],
                family = "go_module",
                fix = "supported",
                state = "qualified",
            ),
        ],
    ),
    tool(
        id = "staticcheck",
        suppressions = _LINT_IGNORE,
        adapters = {"lint": ["go"]},
        config = config(suffixes = [".conf"], files = ["staticcheck.conf"], ships_config = True, stage_native = True),
        severity = severity(categories = {
            "QF": "info",
            "S": "warning",
            "SA": "error",
            "U1000": "warning",
        }),
        support = [
            row(
                capability = "lint",
                classes = ["go"],
                context = "target_coupled",
                family = "go",
                fix = "check_only",
            ),
        ],
    ),
]
