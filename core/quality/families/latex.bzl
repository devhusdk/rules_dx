"""Latex real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "latexindent": {
        "attr": attr.label(default = "//config:tool_latexindent", allow_files = True, cfg = "exec"),
        "config": real_config_flag("//config:config_latexindent"),
        "engine": "split",
        "fallback": "=<label of a latexindent executable>",
        "kind": "file",
        "resources": "light",
        "shard": "latex",
    },
    "chktex": {
        "attr": attr.label(default = "//config:tool_chktex", allow_single_file = True, cfg = "exec"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "latex",
    },
}

SHARD_SPECS = {
    "real_latex_format": {
        "capability": "format",
        "doc": "Additive LaTeX format family aspect (latexindent).",
        "shard": "latex",
    },
    "real_latex_lint": {
        "capability": "lint",
        "doc": "Additive LaTeX lint family aspect (chktex).",
        "shard": "latex",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_latex_format_aspect = real_make_aspect(_CFG, "real_latex_format")

real_latex_lint_aspect = real_make_aspect(_CFG, "real_latex_lint")
