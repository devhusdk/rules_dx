"""Quality tool rows for the fortran family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "config", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "flang",
        adapters = {"typecheck": ["fortran"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["fortran"],
                context = "target_coupled",
                family = "fortran",
                fix = "check_only",
                platforms = LANGS["fortran"]["platforms"],
                unsupported = LANGS["fortran"]["unsupported"],
            ),
        ],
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
            ),
        ],
    ),
]
