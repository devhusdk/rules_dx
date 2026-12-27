"""Haskell documentation shard aspect."""

load("@rules_haskell//haskell:providers.bzl", _HaskellInfo = "HaskellInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/haskell:shard.bzl", "HASKELL_TOOLCHAIN", "haskell_shard_action")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_package", "docs_rule", "docs_shard_groups")

visibility(["//core/quality/testdata", "//haskell/private"])

HASKELL_DOCS_ATTRS = DOCS_ATTRS | {"docs_config": attr.string(doc = "Extra configuration identity recorded on every symbol of the API reference.")}

def _haskell_docs_shard(target, ctx):
    if _HaskellInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary") or ctx.label.name.endswith("_upstream"):
        return None
    if ctx.toolchains[HASKELL_TOOLCHAIN] == None or not target[_HaskellInfo].source_files:
        return None
    return haskell_shard_action(ctx, target[_HaskellInfo], docs_package(ctx), docs_option(ctx, "config", ""), "_dx_docs/" + ctx.label.name, ctx.executable._haskell_extract)

def _real_haskell_docs_aspect_impl(target, ctx):
    action = _haskell_docs_shard(target, ctx)
    return docs_shard_groups(ctx, action.shard, groups = action.groups) if action else []

real_haskell_docs_aspect = aspect(
    implementation = _real_haskell_docs_aspect_impl,
    doc = "Puts the Haskell docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("haskell"),
    attrs = {
        "_haskell_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:haskell_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(HASKELL_TOOLCHAIN, mandatory = False),
    ],
)

haskell_library_docs = docs_rule(real_haskell_docs_aspect)
