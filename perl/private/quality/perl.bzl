"""Perl real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

TOOLS = {
    "perlcritic": {
        "attr": attr.label(default = "//config:tool_perlcritic", allow_files = True, cfg = "exec"),
        "config": real_config_flag("//config:config_perlcritic"),
        "engine": "split",
        "kind": "setting",
        "resources": "light",
        "shard": "perl",
        "target_tool": True,
    },
    "perltidy": {
        "attr": attr.label(default = "//config:tool_perltidy", allow_files = True, cfg = "exec"),
        "config": real_config_flag("//config:config_perltidy"),
        "engine": "split",
        "kind": "setting",
        "resources": "light",
        "shard": "perl",
        "target_tool": True,
    },
}

SHARD_SPECS = {
    "real_perl_format": {
        "capability": "format",
        "doc": "Additive Perl format family aspect (perltidy).",
        "shard": "perl",
    },
    "real_perl_lint": {
        "capability": "lint",
        "doc": "Additive Perl lint family aspect (perlcritic).",
        "shard": "perl",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_perl_format_aspect = real_make_aspect(_CFG, "real_perl_format")

real_perl_lint_aspect = real_make_aspect(_CFG, "real_perl_lint")
