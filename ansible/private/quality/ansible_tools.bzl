"""Quality tool rows for the ansible family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "config", "markers", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "ansible_lint",
        suppressions = markers(["noqa"], [".yaml", ".yml"]),
        adapters = {"lint": ["ansible"]},
        config = config(suffixes = [".ansible-lint", ".yml", ".yaml"], ships_config = True, config_source = "ansible-lint moderate and production profiles"),
        severity = severity(default = "warning", categories = {
            "command-instead-of-module": "error",
            "internal-error": "error",
            "latest": "error",
            "load-failure": "error",
            "no-changed-when": "error",
            "no-log-password": "error",
            "package-latest": "error",
            "risky-file-permissions": "error",
            "risky-shell-pipe": "error",
            "syntax-check": "error",
        }),
        support = [
            row(
                capability = "lint",
                classes = ["ansible"],
                family = "ansible",
                fix = "supported",
                platforms = LANGS["ansible"]["platforms"],
                unsupported = LANGS["ansible"]["unsupported"],
            ),
        ],
        unsafe_fixes = True,
    ),
]
