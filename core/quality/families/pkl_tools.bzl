"""Quality tool rows for the pkl family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "config", "ignore", "markers", "row", "severity", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "pkl",
        suppressions = NO_MARKERS,
        adapters = {
            "format": ["pkl"],
            "typecheck": ["pkl"],
        },
        severity = severity(categories = {"not-checked": "info"}),
        support = [
            row(
                capability = "format",
                classes = ["pkl"],
                family = "pkl",
                fix = "supported",
                state = "qualified",
            ),
            row(
                capability = "typecheck",
                classes = ["pkl"],
                context = "target_coupled",
                family = "pkl",
                fix = "check_only",
                state = "qualified",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "pkl_lsp",
        suppressions = markers([
            ignore(
                ["noinspection"],
                [".pkl"],
                pattern = "^(?:[^\"/]|/[^\"/]|\"(?:[^\"\\\\]|\\\\.)*\")*(?P<marker>//.*\\bnoinspection\\b)",
                reason = "\\s+[\\w.-]+(\\s*,\\s*[\\w.-]+)*\\s",
                template = "// noinspection {rules} {reason}",
            ),
        ]),
        adapters = {"lint": ["pkl"]},
        config = config(kind = "none", ships_config = True),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["pkl"],
                family = "pkl",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_x86_64", "windows_arm64"],
            ),
        ],
    ),
]
