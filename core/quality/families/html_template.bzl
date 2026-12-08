"""Html template real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "djlint": {
        "attr": attr.label(default = "//config:tool_djlint", cfg = "exec", executable = True),
        "config": real_config_flag("//config:config_djlint"),
        "engine": "split",
        "kind": "executable",
        "resources": "medium",
        "shard": "html_template",
    },
}

SHARD_SPECS = {
    "real_html_template_format": {
        "capability": "format",
        "doc": "Additive HTML template format family aspect (djLint).",
        "shard": "html_template",
        "suffix": "-html-template",
    },
    "real_html_template_lint": {
        "capability": "lint",
        "doc": "Additive HTML template lint family aspect (djLint).",
        "shard": "html_template",
        "suffix": "-html-template",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_html_template_format_aspect = real_make_aspect(_CFG, "real_html_template_format")

real_html_template_lint_aspect = real_make_aspect(_CFG, "real_html_template_lint")
