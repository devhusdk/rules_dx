"""Haskell real quality aspects."""

load("//core/quality:compile_check.bzl", "CompileCheckInfo", "compile_check_aspect", "compile_check_hook")
load("//core/quality:family_hooks.bzl", "stage", "without")
load("//core/quality:quality_tool.bzl", "quality_tool_binary")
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
        "config": real_config_flag("//config:config_hlint"),
        "engine": "split",
        "fallback": "an hlint executable",
        "kind": "file",
        "resources": "medium",
        "shard": "haskell",
    },
    "weeder": {
        "engine": "split",
        "fallback": "a weeder executable",
        "kind": "file",
        "reads_staged_names": True,
        "resources": "medium",
        "shard": "haskell",
    },
    "ormolu": {
        "engine": "split",
        "fallback": "an ormolu executable",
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
    inputs = []
    weeder = quality_tool_binary(ctx.attr._weeder, "weeder")[DefaultInfo]

    # The runfiles stay a depset: flattening them here copied weeder's whole
    # runtime into a list on every Haskell target.
    runfiles = [weeder.default_runfiles.files] if weeder.files.to_list() else []
    for i, hie in enumerate(target[CompileCheckInfo].scratch):
        stage(tool_files, inputs, "%s/%d" % (HIE_REL, i), hie)
    return real_context(early_inputs = list(target[CompileCheckInfo].scratch), tool_files = tool_files, inputs = inputs, transitive_inputs = runfiles)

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
