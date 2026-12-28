"""Quality tool rows for the python family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "ignore", "markers", "own_guard", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "notebook_outputs",
        suppressions = NO_MARKERS,
        adapters = {"lint": ["jupyter"]},
        concerns = {"lint": "notebook_outputs"},
        support = [
            row(
                capability = "lint",
                classes = ["jupyter"],
                family = "jupyter",
                fix = "supported",
                state = "qualified",
            ),
        ],
    ),
    tool(
        id = "pydoclint",
        suppressions = own_guard("ruff_suppression"),
        adapters = {"lint": ["python", "python_stub"]},
        concerns = {"lint": "docstrings"},
        config = config(suffixes = [".toml"], ext = "toml", comment = "#", ships_config = True, pyproject_table = "pydoclint"),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["python", "python_stub"],
                family = "python",
                fix = "check_only",
                state = "qualified",
            ),
        ],
    ),
    tool(
        id = "ruff",
        suppressions = markers([
            ignore(
                ["noqa"],
                [".py", ".pyi"],
                pattern = "(?i:noqa) *:",
                reason = " *[A-Z]+[0-9]+\\b([ ,]+[A-Z]+[0-9]+\\b)*",
                template = "# noqa: {rules} {reason}",
                place = "line_end",
                never = ["invalid-syntax"],
            ),
            ignore(
                ["ruff: ignore", "ruff: disable", "ruff: file-ignore"],
                [".py", ".pyi"],
                pattern = "\\bruff *: *(ignore|disable|file-ignore) *\\[",
                reason = "[^\\]]*\\]",
                template = "# ruff: ignore[{rules}] {reason}",
            ),
            ignore(["noqa"], [".py", ".pyi"], pattern = "(?i:noqa)", enforced_by = "PGH004"),
        ]),
        adapters = {
            "format": ["python", "python_stub", "jupyter"],
            "lint": ["python", "python_stub", "jupyter"],
        },
        config = config(
            suffixes = [".toml"],
            files = [".ruff.toml", "ruff.toml"],
            ext = "toml",
            comment = "#",
            extend_base = "extend = \"{base}\"\n",
            pyproject_table = "ruff",
            references = ["toml:extend"],
            rule_keys = ["lint.select", "lint.ignore", "lint.per-file-ignores"],
            init_order = 1,
            family = "python",
            ships_config = True,
        ),
        severity = severity(
            default = "warning",
            categories = {
                "E9": "error",
                "F82": "error",
                "S1": "error",
                "S2": "error",
                "S3": "error",
                "S4": "error",
                "S5": "error",
                "S6": "error",
                "S7": "error",
                "not-a-python-notebook": "info",
            },
        ),
        support = [
            row(
                capability = "format",
                classes = ["python", "python_stub"],
                family = "python",
                fix = "supported",
                state = "qualified",
            ),
            row(
                capability = "lint",
                classes = ["python", "python_stub"],
                family = "python",
                fix = "supported",
                state = "qualified",
            ),
            row(
                capability = "format",
                classes = ["jupyter"],
                family = "jupyter",
                fix = "supported",
                state = "qualified",
            ),
            row(
                capability = "lint",
                classes = ["jupyter"],
                family = "jupyter",
                fix = "supported",
                state = "qualified",
            ),
        ],
        unsafe_fixes = True,
    ),
    tool(
        id = "ty",
        suppressions = markers([
            ignore(
                ["ty: ignore"],
                [".py", ".pyi"],
                pattern = "\\bty *: *ignore *\\[",
                reason = "[^\\]]*\\]",
                template = "# ty: ignore[{rules}] {reason}",
                place = "line_end",
                never = ["invalid-syntax"],
            ),
            ignore(
                ["type: ignore[ty:"],
                [".py", ".pyi"],
                pattern = "\\btype *: *ignore *\\[[^\\]]*\\bty:",
                reason = "[^\\]]*\\]",
                template = "# type: ignore[ty:{rules}] {reason}",
            ),
            ignore(["ty: ignore"], [".py", ".pyi"], pattern = "\\bty *: *ignore", enforced_by = "blanket-ignore-comment"),
        ]),
        adapters = {"typecheck": ["jupyter", "python", "python_stub"]},
        config = config(suffixes = [".toml"], files = ["ty.toml"], ext = "toml", comment = "#", ships_config = True, pyproject_table = "ty"),
        severity = severity(default = "error", categories = {"not-a-python-notebook": "info"}),
        support = [
            row(
                capability = "typecheck",
                classes = ["python", "python_stub"],
                context = "target_coupled",
                family = "python",
                fix = "check_only",
                state = "qualified",
            ),
            row(
                capability = "typecheck",
                classes = ["jupyter"],
                context = "target_coupled",
                family = "jupyter",
                fix = "check_only",
                state = "qualified",
            ),
        ],
    ),
]
