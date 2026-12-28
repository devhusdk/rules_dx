"""Quality tool rows for the ansible family."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:tool_defs.bzl", "config", "ignore", "markers", "row", "severity", "tool")

visibility(["//tools/quality"])

TOOLS = [
    tool(
        id = "ansible_lint",
        suppressions = markers([ignore(["noqa"], [".yaml", ".yml"], reason = ":?[ \\t]*\\w[\\w-]*(?:\\[[\\w-]+\\])?", template = "# {reason}\n# noqa: {rules}", beside = "above")]),
        adapters = {"lint": ["ansible"]},
        config = config(
            suffixes = [".ansible-lint", ".yml", ".yaml"],
            files = [".ansible-lint", ".ansible-lint.yml", ".ansible-lint.yaml", ".config/ansible-lint.yml", ".config/ansible-lint.yaml"],
            beside = [".ansible-lint-ignore", ".config/ansible-lint-ignore.txt"],
            ext = "yaml",
            ships_config = True,
            config_source = "ansible-lint moderate and production profiles",
        ),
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
            ),
        ],
        unsafe_fixes = True,
    ),
]
