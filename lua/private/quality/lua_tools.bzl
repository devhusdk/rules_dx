"""Quality tool rows for the lua family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "QUALITY_CRATES_UNSUPPORTED", "config", "ignore", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "luals",
        suppressions = markers([
            ignore(
                ["---@diagnostic disable"],
                [".lua"],
                pattern = "^--(-|\\[=*\\[)\\s*@diagnostic\\s+disable-next-line",
                reason = "\\s*:\\s*[\\w-]+(\\s*,\\s*[\\w-]+)*\\s",
                template = "---@diagnostic disable-next-line: {rules} {reason}",
            ),
            ignore(
                ["---@diagnostic disable"],
                [".lua"],
                pattern = "^--(-|\\[=*\\[)\\s*@diagnostic\\s+disable-line",
                reason = "\\s*:\\s*[\\w-]+(\\s*,\\s*[\\w-]+)*\\s",
                template = "---@diagnostic disable-line: {rules} {reason}",
            ),
            ignore(
                ["---@diagnostic disable"],
                [".lua"],
                pattern = "^--(-|\\[=*\\[)\\s*@diagnostic\\s+disable",
                reason = "(-next-line|-line)?\\s*:\\s*[\\w-]+(\\s*,\\s*[\\w-]+)*\\s",
                template = "---@diagnostic disable: {rules} {reason}",
            ),
        ]),
        adapters = {"typecheck": ["lua"]},
        config = config(suffixes = [".json", ".jsonc"], files = [".luarc.json", ".luarc.jsonc"], ext = "json", ships_config = True),
        severity = severity(default = "warning", categories = {
            "luals/assign-type-mismatch": "error",
            "luals/cast-type-mismatch": "error",
            "luals/error": "error",
            "luals/param-type-mismatch": "error",
            "luals/return-type-mismatch": "error",
        }),
        support = [
            row(
                capability = "typecheck",
                classes = ["lua"],
                context = "target_coupled",
                family = "lua",
                fix = "check_only",
            ),
        ],
    ),
    tool(
        id = "selene",
        suppressions = markers([
            ignore(
                ["selene: allow"],
                [".lua"],
                pattern = "^--#\\s*selene\\s*:\\s*allow\\s*\\(",
                reason = "[^)]*\\)",
                template = "--# selene: allow({rules}) {reason}",
            ),
            ignore(
                ["selene: allow"],
                [".lua"],
                pattern = "selene\\s*:\\s*allow\\s*\\(",
                reason = "[^)]*\\)",
                template = "-- selene: allow({rules}) {reason}",
            ),
        ]),
        adapters = {"lint": ["lua"]},
        config = config(
            suffixes = [".toml"],
            files = ["selene.toml"],
            ext = "toml",
            comment = "#",
            references = ["std:toml:std", "std:toml:selene.base", "std:yaml:base"],
            provided = ["lua51", "lua52", "lua53", "lua54", "luau"],
            ships_config = True,
            nearest = True,
        ),
        severity = severity(default = "warning"),
        support = [
            row(
                capability = "lint",
                classes = ["lua"],
                family = "lua",
                fix = "check_only",
                platforms = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_x86_64"],
                unsupported = QUALITY_CRATES_UNSUPPORTED,
                state = "qualified",
            ),
        ],
    ),
    tool(
        id = "stylua",
        suppressions = unguarded(["stylua: ignore"], LAYOUT_ONLY),
        adapters = {"format": ["lua"]},
        config = config(
            suffixes = [".toml"],
            files = ["stylua.toml", ".stylua.toml"],
            ext = "toml",
            comment = "#",
            ships_config = True,
            nearest = True,
        ),
        support = [
            row(
                capability = "format",
                classes = ["lua"],
                family = "lua",
                fix = "supported",
                state = "qualified",
            ),
        ],
    ),
]
