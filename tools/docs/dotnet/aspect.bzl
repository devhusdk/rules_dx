"""C# and F# documentation shard aspect."""

load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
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
    driver = helper_target(ctx.attr._csharp_driver if info.language == "csharp" else ctx.attr._fsharp_driver).files_to_run
    package = docs_option(ctx, "package", info.assembly)
    action = dotnet_shard_action(ctx, info, package, "_dx_docs/" + ctx.label.name, driver, helper_target(ctx.attr._dotnet_extract).files_to_run)
    return docs_shard_groups(ctx, action.shard, {"api_json": depset([action.api_json]), "srcs_manifest": depset([action.manifest])}, package = package)

real_dotnet_docs_aspect = aspect(
    implementation = _real_dotnet_docs_aspect_impl,
    doc = "Puts the C# and F# docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("dotnet"),
    attrs = {
        "_csharp_driver": helper_attr("csharp_api"),
        "_dotnet_extract": helper_attr("dotnet_extract"),
        "_fsharp_driver": helper_attr("fsharp_api"),
    },
    fragments = ["cpp"],
    requires = [dotnet_docs_collect_aspect],
)

dotnet_library_docs = docs_rule(real_dotnet_docs_aspect)
