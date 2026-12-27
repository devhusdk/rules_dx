"""Go documentation shard aspect."""

load("@rules_go//go:def.bzl", "GoInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")
load(":shard.bzl", "go_shard_action")

visibility(["//core/quality/testdata", "//go/private"])

GO_DOCS_ATTRS = DOCS_ATTRS | {
    "docs_build_tags": attr.string_list(doc = "Go build tags the API reference evaluates build constraints with."),
    "docs_goarch": attr.string(default = "amd64", doc = "GOARCH the API reference evaluates build constraints for."),
    "docs_goos": attr.string(default = "linux", doc = "GOOS the API reference evaluates build constraints for."),
}

def _real_go_docs_aspect_impl(target, ctx):
    if GoInfo not in target or DocsShardInfo in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return []
    info = target[GoInfo]
    package = docs_option(ctx, "package", info.importpath)
    if not package:
        return []
    action = go_shard_action(
        ctx,
        info,
        package,
        "_dx_docs/" + ctx.label.name,
        ctx.executable._driver,
        ctx.executable._go_extract,
        goos = docs_option(ctx, "goos", "linux"),
        goarch = docs_option(ctx, "goarch", "amd64"),
        tags = docs_option(ctx, "build_tags", []),
    )
    groups = {"godoc_json": depset([action.json]), "srcs_manifest": depset([action.manifest])}
    return docs_shard_groups(ctx, action.shard, groups, package = package)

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
