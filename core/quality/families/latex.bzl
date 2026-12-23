"""Latex real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "latexindent": {
        "fallback": "a latexindent executable",
        "kind": "file",
        "resources": "light",
    },
    "chktex": {
        "kind": "file",
        "resources": "light",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "latex",
)

MEMBER = real_member(_CFG)

real_latex_format_aspect = real_make_aspect(_CFG, "real_latex_format")

real_latex_lint_aspect = real_make_aspect(_CFG, "real_latex_lint")
