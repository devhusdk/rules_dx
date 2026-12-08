"""Haskell real quality aspects."""

load("//core/quality:compile_check.bzl", "CompileCheckInfo", "compile_check_aspect", "compile_check_hook")
load("//core/quality:family_hooks.bzl", "stage", "without")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")

HIE_REL = "weeder.hie"

TOOLS = {
    "ghc": {
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "haskell",
        "split_typecheck": True,
    },
    "hlint": {
        "attr": attr.label(default = "//config:tool_hlint", allow_files = True, cfg = "exec"),
        "config": real_config_flag("//config:config_hlint"),
        "engine": "split",
        "fallback": "=<label of an hlint executable>",
        "kind": "file",
        "resources": "medium",
        "shard": "haskell",
    },
    "weeder": {
        "attr": attr.label(default = "//config:tool_weeder", allow_files = True, cfg = "exec"),
        "engine": "split",
        "fallback": "=<label of a weeder executable>",
        "kind": "file",
        "reads_staged_names": True,
        "resources": "medium",
        "shard": "haskell",
    },
    "ormolu": {
        "attr": attr.label(default = "//config:tool_ormolu", allow_files = True, cfg = "exec"),
        "engine": "split",
        "fallback": "=<label of an ormolu executable>",
        "kind": "file",
        "resources": "medium",
        "shard": "haskell",
    },
}

SHARD_SPECS = {
    "real_haskell_format": {
        "capability": "format",
        "doc": "Additive Haskell format family aspect (ormolu).",
        "shard": "haskell",
    },
    "real_haskell_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Haskell typecheck family aspect (ghc -fno-code replay of the compile action).",
        "requires": [compile_check_aspect],
        "shard": "haskell",
    },
    "real_haskell_lint": {
        "capability": "lint",
        "doc": "Additive Haskell lint family aspect (hlint, weeder).",
        "requires": [compile_check_aspect],
        "shard": "haskell",
    },
}

HOOK_ORDER = []

HOOKS = {}

def _weeder_hook(target, ctx, resolved, _capability, _what, _shared):
    if CompileCheckInfo not in target or target[CompileCheckInfo].tool != "ghc":
        return without(resolved, "weeder")
    tool_files = []
    inputs = list(ctx.attr._weeder[DefaultInfo].default_runfiles.files.to_list()) if ctx.files._weeder else []
    for i, hie in enumerate(target[CompileCheckInfo].scratch):
        stage(tool_files, inputs, "%s/%d" % (HIE_REL, i), hie)
    return real_context(early_inputs = list(target[CompileCheckInfo].scratch), tool_files = tool_files, inputs = inputs)

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = ["ghc", "weeder"],
    context_hooks = {"ghc": compile_check_hook("ghc"), "weeder": _weeder_hook},
)

MEMBER = real_member(_CFG)

real_haskell_format_aspect = real_make_aspect(_CFG, "real_haskell_format")

real_haskell_lint_aspect = real_make_aspect(_CFG, "real_haskell_lint")

real_haskell_typecheck_aspect = real_make_aspect(_CFG, "real_haskell_typecheck")
