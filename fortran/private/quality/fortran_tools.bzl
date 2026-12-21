"""Quality tool rows for the fortran family."""

load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "flang",
        adapters = {"typecheck": ["fortran"]},
    ),
    tool(
        id = "fortitude",
        adapters = {"lint": ["fortran"]},
        config = config(suffixes = [".toml"], ships_config = True),
        severity = severity(
            categories = {
                "C": "error",
                "OB": "error",
                "PORT": "error",
            },
            default = "warning",
        ),
        support = [
            row(
                capability = "lint",
                classes = ["fortran"],
                family = "fortran",
                fix = "check_only",
                platforms = ["linux_x86_64"],
            ),
        ],
    ),
]
