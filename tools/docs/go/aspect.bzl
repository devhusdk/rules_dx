"""Go documentation shard aspect."""

load("@rules_go//go:def.bzl", "GoInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/go:defs.bzl", "go_shard_action")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")

visibility(["//core/quality/testdata", "//go/private"])

GO_DOCS_ATTRS = DOCS_ATTRS

def _real_go_docs_aspect_impl(target, ctx):
    if GoInfo not in target or DocsShardInfo in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return []
    info = target[GoInfo]
    if not info.importpath:
        return []
    action = go_shard_action(ctx, info, docs_option(ctx, "package", ""), "_dx_docs/" + ctx.label.name, ctx.executable._driver, ctx.executable._go_extract)
    return docs_shard_groups(ctx, action.shard, package = action.package)

real_go_docs_aspect = aspect(
    implementation = _real_go_docs_aspect_impl,
    doc = "Puts the Go docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("go"),
    attrs = {
        "_driver": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//:dx_godoc_json"),
            executable = True,
        ),
        "_go_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:go_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
)

go_library_docs = docs_rule(real_go_docs_aspect)
