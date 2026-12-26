"""Quality tool rows for the ruby family."""

load("//core/quality:tool_defs.bzl", "config", "markers", "own_guard", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "rubocop",
        suppressions = markers(["rubocop:disable"], [".rake", ".rb"]),
        adapters = {"format": ["ruby"], "lint": ["ruby"]},
        config = config(
            suffixes = [".yml", ".yaml"],
            ships_config = True,
        ),
        severity = severity(default = "warning", categories = {"Security/": "error"}),
        support = [
            row(
                capability = "format",
                classes = ["ruby"],
                family = "ruby",
                fix = "supported",
            ),
            row(
                capability = "lint",
                classes = ["ruby"],
                family = "ruby",
                fix = "check_only",
            ),
        ],
        unsafe_fixes = True,
    ),
    tool(
        id = "sorbet",
        suppressions = own_guard("Sorbet/StrictSigil"),
        adapters = {"typecheck": ["ruby"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["ruby"],
                context = "target_coupled",
                family = "ruby",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64"],
                unsupported = {
                    "windows_arm64": "Sorbet ships no Windows build",
                    "windows_x86_64": "Sorbet ships no Windows build",
                },
            ),
        ],
    ),
]
