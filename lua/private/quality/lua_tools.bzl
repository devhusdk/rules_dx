"""Quality tool rows for the lua family."""

load("//core/quality:tool_defs.bzl", "LAYOUT_ONLY", "QUALITY_CRATES_UNSUPPORTED", "config", "ignore", "markers", "row", "severity", "tool", "unguarded")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "luals",
        suppressions = markers([ignore(["---@diagnostic"], [".lua"])]),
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
        suppressions = markers([ignore(["selene: allow"], [".lua"])]),
        adapters = {"lint": ["lua"]},
        config = config(suffixes = [".toml"], ships_config = True, unread = ["selene.toml"]),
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
