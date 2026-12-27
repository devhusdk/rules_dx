"""C# and F# documentation shard aspect."""

load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")
load(":shard.bzl", "DotnetDocsInfo", "dotnet_docs_collect_aspect", "dotnet_docs_supported", "dotnet_shard_action")

visibility(["//core/quality/testdata", "//csharp/private", "//fsharp/private"])

DOTNET_DOCS_ATTRS = DOCS_ATTRS

def _real_dotnet_docs_aspect_impl(target, ctx):
    if DocsShardInfo in target or DotnetDocsInfo not in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return []
    info = target[DotnetDocsInfo]
    if not dotnet_docs_supported(info):
        return []
    driver = ctx.executable._csharp_driver if info.language == "csharp" else ctx.executable._fsharp_driver
    package = docs_option(ctx, "package", info.assembly)
    action = dotnet_shard_action(ctx, info, package, "_dx_docs/" + ctx.label.name, driver, ctx.executable._dotnet_extract)
    return docs_shard_groups(ctx, action.shard, {"api_json": depset([action.api_json]), "srcs_manifest": depset([action.manifest])}, package = package)

real_dotnet_docs_aspect = aspect(
    implementation = _real_dotnet_docs_aspect_impl,
    doc = "Puts the C# and F# docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("dotnet"),
    attrs = {
        "_csharp_driver": attr.label(
            cfg = "exec",
            default = Label("//tools/docs/dotnet/csharp:csharp_api_pinned"),
            executable = True,
        ),
        "_dotnet_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:dotnet_extract"),
            executable = True,
        ),
        "_fsharp_driver": attr.label(
            cfg = "exec",
            default = Label("//tools/docs/dotnet/fsharp:fsharp_api_pinned"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    requires = [dotnet_docs_collect_aspect],
)

dotnet_library_docs = docs_rule(real_dotnet_docs_aspect)
