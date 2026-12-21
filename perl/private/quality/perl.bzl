"""Perl real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member", "real_target_tool")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "perlcritic": {
        "config": real_config_flag("//config:config_perlcritic"),
        "engine": "split",
        "kind": "setting",
        "resources": "light",
        "shard": "perl",
        "target_tool": real_target_tool("perl_library, perl_binary or perl_test", "@rules_dx//perl:defs.bzl", "@rules_dx//config:tool_perlcritic_default"),
    },
    "perltidy": {
        "config": real_config_flag("//config:config_perltidy"),
        "engine": "split",
        "kind": "setting",
        "resources": "light",
        "shard": "perl",
        "target_tool": real_target_tool("perl_library, perl_binary or perl_test", "@rules_dx//perl:defs.bzl", "@rules_dx//config:tool_perltidy_fallback"),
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

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_perl_format_aspect = real_make_aspect(_CFG, "real_perl_format")

real_perl_lint_aspect = real_make_aspect(_CFG, "real_perl_lint")
