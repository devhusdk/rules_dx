"""Haskell real quality aspects."""

load("//core/quality:compile_check.bzl", "CompileCheckInfo", "compile_check_aspect", "compile_check_hook")
load("//core/quality:family_hooks.bzl", "LISTED_ONLY", "included_reason", "runs", "stage", "without", "without_attributes")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//tools/testing/conformance"])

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
        "requires": [compile_check_aspect],
    },
    "real_haskell_lint": {
        "requires": [compile_check_aspect],
    },
}

def _weeder_hook(target, ctx, resolved, _capability, _what, _shared):
    resolved, notes = without_attributes(ctx.rule.files, resolved, "weeder", ["extra_srcs"], ["srcs"], included_reason("extra_srcs"))
    if not runs(resolved, "weeder"):
        return real_context(resolved = resolved, notes = notes)
    if CompileCheckInfo not in target or target[CompileCheckInfo].tool != "ghc":
        return without(resolved, "weeder", LISTED_ONLY, notes)
    info = target[CompileCheckInfo]
    tool_files = []
    inputs = []
    for i, hie in enumerate(info.scratch):
        stage(tool_files, inputs, "%s/%d" % (HIE_REL, i), hie)
    roots = ["main", info.main_function] if info.main_function else ["library"] + info.hidden_modules
    return real_context(resolved = resolved, notes = notes, early_inputs = list(info.scratch), tool_files = tool_files, inputs = inputs, options = {"args": roots})

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "haskell",
    hook_order = ["ghc", "weeder"],
    context_hooks = {"ghc": compile_check_hook("ghc", included = "extra_srcs"), "weeder": _weeder_hook},
)

MEMBER = real_member(_CFG)

real_haskell_format_aspect = real_make_aspect(_CFG, "real_haskell_format")

real_haskell_lint_aspect = real_make_aspect(_CFG, "real_haskell_lint")

real_haskell_typecheck_aspect = real_make_aspect(_CFG, "real_haskell_typecheck")
