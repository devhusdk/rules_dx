"""Perl real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member", "real_target_tool")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "perlcritic": {
        "kind": "setting",
        "resources": "light",
        "target_tool": real_target_tool("perl_library, perl_binary or perl_test", "@rules_dx//perl:defs.bzl", "@rules_dx//config:tool_perlcritic_default"),
    },
    "perltidy": {
        "kind": "setting",
        "resources": "light",
        "target_tool": real_target_tool("perl_library, perl_binary or perl_test", "@rules_dx//perl:defs.bzl", "@rules_dx//config:tool_perltidy_fallback"),
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "perl",
)

MEMBER = real_member(_CFG)

real_perl_format_aspect = real_make_aspect(_CFG, "real_perl_format")

real_perl_lint_aspect = real_make_aspect(_CFG, "real_perl_lint")
