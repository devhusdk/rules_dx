"""Quality tool rows for the swift family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "RULE_NAME", "config", "ignore", "markers", "row", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "swiftc",
        suppressions = markers([
            ignore(
                ["@diagnose"],
                [".swift"],
                pattern = "^@diagnose\\s*\\([^)]*\\bas\\s*:\\s*ignored\\b",
                reason = "(?s:.*?)\\breason\\s*:\\s*\"(?P<reason>[^\"]*)\"",
                template = "@diagnose({rules}, as: ignored, reason: \"{reason}\")",
            ),
        ]),
        adapters = {"typecheck": ["swift"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["swift"],
                context = "target_coupled",
                family = "swift",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "swift_format",
        suppressions = unguarded(["swift-format-ignore"], LAYOUT_ONLY),
        adapters = {"format": ["swift"]},
        config = config(
            suffixes = [".swift-format", ".json"],
            files = [".swift-format"],
            ext = "json",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["swift"],
                context = "target_coupled",
                family = "swift",
                fix = "supported",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "swift_lint",
        suppressions = markers([ignore(["swift-format-ignore"], [".swift"], reason = "(?:-file)?:[ \\t]*\\w+(?:[ \\t]*,[ \\t]*\\w+)*\\s*$", template = "// {reason}\n// swift-format-ignore: {rules}", beside = "above")]),
        adapters = {"lint": ["swift"]},
        config = config(
            suffixes = [".swift-format", ".json"],
            files = [".swift-format"],
            ext = "json",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["swift"],
                context = "target_coupled",
                family = "swift",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "swiftlint",
        suppressions = markers([
            ignore(
                ["swiftlint:disable"],
                [".swift"],
                pattern = "swiftlint:\\s*disable:next",
                reason = "(\\s+" + RULE_NAME + ")+\\s* - ",
                template = "// swiftlint:disable:next {rules} - {reason}",
            ),
            ignore(
                ["swiftlint:disable"],
                [".swift"],
                pattern = "swiftlint:\\s*disable:this",
                reason = "(\\s+" + RULE_NAME + ")+\\s* - ",
                template = "// swiftlint:disable:this {rules} - {reason}",
            ),
            ignore(
                ["swiftlint:disable"],
                [".swift"],
                pattern = "swiftlint:\\s*disable:previous",
                reason = "(\\s+" + RULE_NAME + ")+\\s* - ",
                template = "// swiftlint:disable:previous {rules} - {reason}",
            ),
            ignore(
                ["swiftlint:disable"],
                [".swift"],
                pattern = "swiftlint:\\s*disable",
                reason = "(:(next|this|previous))?(\\s+" + RULE_NAME + ")+\\s* - ",
                template = "// swiftlint:disable {rules} - {reason}",
            ),
        ]),
        adapters = {"lint": ["swift"]},
        concerns = {"lint": "likely_bugs"},
        config = config(
            suffixes = [".yml"],
            files = [".swiftlint.yml"],
            ext = "yml",
            comment = "#",
            references = ["yaml:child_config", "yaml:parent_config", "yaml:baseline"],
            ships_config = True,
        ),
        support = [
            row(
                capability = "lint",
                classes = ["swift"],
                family = "swift",
                fix = "check_only",
            ),
        ],
    ),
]
