"""Zig real quality aspects."""

load("//core/quality:compile_check.bzl", "compile_check_aspect", "compile_check_hook")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_target_tool")

visibility(["//core/quality", "//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "zig": {
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "zig",
        "split_typecheck": True,
    },
    "zig_ast_check": {
        "engine": "split",
        "kind": "setting",
        "resources": "tiny",
        "shard": "zig",
        "target_tool": real_target_tool("zig_library, zig_binary or zig_test", "@rules_dx//zig:defs.bzl", "@rules_dx//config:tool_zig_ast_check_fallback"),
    },
    "zig_fmt": {
        "engine": "split",
        "kind": "setting",
        "resources": "tiny",
        "shard": "zig",
        "target_tool": real_target_tool("zig_library, zig_binary or zig_test", "@rules_dx//zig:defs.bzl", "@rules_dx//config:tool_zig_fmt_fallback"),
    },
}

SHARD_SPECS = {
    "real_zig_format": {
        "capability": "format",
        "doc": "Additive Zig format family aspect (zig fmt).",
        "shard": "zig",
    },
    "real_zig_lint": {
        "capability": "lint",
        "doc": "Additive Zig lint family aspect (zig ast-check).",
        "shard": "zig",
    },
    "real_zig_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Zig typecheck family aspect (zig -fno-emit-bin replay of the compile action).",
        "requires": [compile_check_aspect],
        "shard": "zig",
    },
}

def _zig_ast_check_hook(_target, _ctx, _resolved, _capability, _what, _shared):
    return real_context()

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = ["zig", "zig_ast_check"],
    context_hooks = {"zig": compile_check_hook("zig"), "zig_ast_check": _zig_ast_check_hook},
)

MEMBER = real_member(_CFG)

real_zig_format_aspect = real_make_aspect(_CFG, "real_zig_format")

real_zig_lint_aspect = real_make_aspect(_CFG, "real_zig_lint")

real_zig_typecheck_aspect = real_make_aspect(_CFG, "real_zig_typecheck")
