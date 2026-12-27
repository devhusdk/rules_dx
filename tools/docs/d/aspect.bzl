"""D documentation shard aspect."""

load("@rules_d//d/private:providers.bzl", _DInfo = "DInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/d:defs.bzl", "D_TOOLCHAIN", "d_shard_action")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")

visibility(["//core/quality/testdata", "//d/private"])

D_DOCS_ATTRS = DOCS_ATTRS

def _d_docs_shard(target, ctx):
    if _DInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary") or ctx.label.name.endswith("_upstream"):
        return None
    own = [f for f in getattr(ctx.rule.files, "srcs", []) if f.extension in ("d", "di")]
    if not own or ctx.toolchains[D_TOOLCHAIN] == None:
        return None
    return d_shard_action(ctx, target[_DInfo], own, docs_package(ctx), "", "_dx_docs/" + ctx.label.name, ctx.executable._d_extract).shard

def _real_d_docs_aspect_impl(target, ctx):
    return docs_shard_groups(ctx, _d_docs_shard(target, ctx))

real_d_docs_aspect = aspect(
    implementation = _real_d_docs_aspect_impl,
    doc = "Puts the D docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("d"),
    attrs = {
        "_d_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:d_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(D_TOOLCHAIN, mandatory = False),
    ],
)

d_library_docs = docs_rule(real_d_docs_aspect)
