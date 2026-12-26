"""Zig real quality aspects."""

load("//core/quality:carried_tools.bzl", "carried_tools_aspect")
load("//core/quality:compile_check.bzl", "COMPILE_CHECK_MNEMONICS", "compile_check_aspect", "compile_check_hook")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_target_tool")

visibility(["//core/quality", "//core/quality/testdata", "//tools/testing/conformance", "//zig/tests", "@dx_quality//..."])

TOOLS = {
    "zig": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "zig_ast_check": {
        "kind": "setting",
        "resources": "tiny",
        "target_tool": real_target_tool("zig_library, zig_binary or zig_test", "@rules_dx//zig:defs.bzl", "@rules_dx//config:tool_zig_ast_check_fallback"),
    },
    "zig_fmt": {
        "kind": "setting",
        "resources": "tiny",
        "target_tool": real_target_tool("zig_library, zig_binary or zig_test", "@rules_dx//zig:defs.bzl", "@rules_dx//config:tool_zig_fmt_fallback"),
    },
}

zig_carried_tools_aspect = carried_tools_aspect([Label("//zig/private:defs.bzl")], TOOLS)

SHARD_SPECS = {
    "real_zig_format": {"capability": "format", "requires": [zig_carried_tools_aspect]},
    "real_zig_lint": {"capability": "lint", "requires": [zig_carried_tools_aspect]},
    "real_zig_typecheck": {
        "doc": "Additive Zig typecheck family aspect (zig -fno-emit-bin replay of the compile action).",
        "replayed_mnemonics": COMPILE_CHECK_MNEMONICS,
        "requires": [compile_check_aspect],
    },
}

_REACHED_ONLY = "it does not check a library on its own; nothing to do if a zig_binary or zig_test uses these files, otherwise add a zig_test that uses them"

def _zig_ast_check_hook(_target, _ctx, _resolved, _capability, _what, _shared):
    return real_context()

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "zig",
    hook_order = ["zig", "zig_ast_check"],
    context_hooks = {"zig": compile_check_hook("zig", unchecked = _REACHED_ONLY), "zig_ast_check": _zig_ast_check_hook},
)

MEMBER = real_member(_CFG)

real_zig_format_aspect = real_make_aspect(_CFG, "real_zig_format")

real_zig_lint_aspect = real_make_aspect(_CFG, "real_zig_lint")

real_zig_typecheck_aspect = real_make_aspect(_CFG, "real_zig_typecheck")
