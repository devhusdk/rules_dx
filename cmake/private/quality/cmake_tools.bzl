"""Quality tool rows for the cmake family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "config", "ignore", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "cmakelint",
        suppressions = markers([ignore(["lint_cmake:"], [".cmake", "CMakeLists.txt"], reason = "(?:[ \\t]*,?[ \\t]*[+-][\\w/]+)+\\s*$", template = "# {reason}\n# lint_cmake: -{rules}", beside = "above")]),
        adapters = {"lint": ["cmake"]},
        config = config(
            suffixes = [".cmakelintrc"],
            files = [".cmakelintrc"],
            ext = "cmakelintrc",
            ships_config = True,
            nearest = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["cmake"],
                family = "cmake",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "gersemi",
        suppressions = unguarded(["gersemi: off"], LAYOUT_ONLY),
        adapters = {"format": ["cmake"]},
        config = config(
            suffixes = [".gersemirc", ".yaml", ".yml"],
            files = [".gersemirc"],
            ext = "yaml",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["cmake"],
                family = "cmake",
                fix = "supported",
            ),
        ],
    ),
]
