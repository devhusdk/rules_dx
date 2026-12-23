"""Haskell real quality aspects."""

load("//core/quality:compile_check.bzl", "COMPILE_CHECK_MNEMONICS", "CompileCheckInfo", "compile_check_aspect", "compile_check_hook")
load("//core/quality:family_hooks.bzl", "stage", "without")
load("//core/quality:quality_tool.bzl", "quality_tool_binary")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

HIE_REL = "weeder.hie"

TOOLS = {
    "ghc": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "hlint": {
        "fallback": "an hlint executable",
        "kind": "file",
        "resources": "medium",
    },
    "weeder": {
        "fallback": "a weeder executable",
        "kind": "file",
        "reads_staged_names": True,
        "resources": "medium",
    },
    "ormolu": {
        "fallback": "an ormolu executable",
        "kind": "file",
        "resources": "medium",
    },
}

SHARD_SPECS = {
    "real_haskell_typecheck": {
        "doc": "Additive Haskell typecheck family aspect (ghc -fno-code replay of the compile action).",
        "replayed_mnemonics": COMPILE_CHECK_MNEMONICS,
        "requires": [compile_check_aspect],
    },
    "real_haskell_lint": {
        "replayed_mnemonics": COMPILE_CHECK_MNEMONICS,
        "requires": [compile_check_aspect],
    },
}

def _weeder_hook(target, ctx, resolved, _capability, _what, _shared):
    if CompileCheckInfo not in target or target[CompileCheckInfo].tool != "ghc":
        return without(resolved, "weeder")
    tool_files = []
    inputs = []
    weeder = quality_tool_binary(ctx.attr._weeder, "weeder")[DefaultInfo]

    runfiles = [weeder.default_runfiles.files] if weeder.files.to_list() else []
    for i, hie in enumerate(target[CompileCheckInfo].scratch):
        stage(tool_files, inputs, "%s/%d" % (HIE_REL, i), hie)
    return real_context(early_inputs = list(target[CompileCheckInfo].scratch), tool_files = tool_files, inputs = inputs, transitive_inputs = runfiles)

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "haskell",
    hook_order = ["ghc", "weeder"],
    context_hooks = {"ghc": compile_check_hook("ghc"), "weeder": _weeder_hook},
)

MEMBER = real_member(_CFG)

real_haskell_format_aspect = real_make_aspect(_CFG, "real_haskell_format")

real_haskell_lint_aspect = real_make_aspect(_CFG, "real_haskell_lint")

real_haskell_typecheck_aspect = real_make_aspect(_CFG, "real_haskell_typecheck")
