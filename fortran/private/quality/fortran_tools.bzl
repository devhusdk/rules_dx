"""Quality tool rows for the fortran family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "ignore", "markers", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "flang",
        suppressions = NO_MARKERS,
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
        suppressions = markers([
            ignore(
                ["! allow("],
                [".f", ".f03", ".f08", ".f90", ".f95"],
                pattern = "!+\\s*allow\\(",
                reason = "[^)]*\\)(?P<reason>[^)!]*)(![^)]*)?$",
                template = "! allow({rules}) {reason}",
            ),
        ]),
        adapters = {"lint": ["fortran"]},
        config = config(suffixes = [".toml"], files = [".fortitude.toml", "fortitude.toml"], ext = "toml", comment = "#", ships_config = True, pyproject_table = "fortitude"),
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
