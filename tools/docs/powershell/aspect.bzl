"""PowerShell documentation shard aspect."""

load("@rules_powershell//powershell:defs.bzl", _PwshInfo = "PwshInfo")
load("//core:rlocation.bzl", "repo_relative_path")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")
load("//tools/docs/powershell:shard.bzl", "powershell_shard_action")

visibility(["//core/quality/testdata", "//powershell/private"])

POWERSHELL_DOCS_ATTRS = DOCS_ATTRS | {
    "docs_config": attr.string(doc = "Extra configuration identity recorded on every symbol of the API reference."),
    "docs_manifest": attr.label(allow_single_file = [".psd1"], doc = "The module manifest the API reference reads; defaults to the one .psd1 in srcs, if any."),
}

def _real_powershell_docs_aspect_impl(target, ctx):
    if _PwshInfo not in target or DocsShardInfo in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return []
    files = sorted(getattr(ctx.rule.files, "srcs", []), key = lambda f: repo_relative_path(f.short_path))
    sources = [f for f in files if f.extension in ("ps1", "psm1")]
    chosen = getattr(ctx.rule.file, "docs_manifest", None)
    manifests = [chosen] if chosen else [f for f in files if f.extension == "psd1"]
    if not sources or len(manifests) > 1:
        return []
    manifest = manifests[0] if manifests else None
    package = docs_option(ctx, "package", manifest.basename.removesuffix(".psd1") if manifest else ctx.label.name)
    pwsh = ctx.attr._pwsh[platform_common.ToolchainInfo]
    action = powershell_shard_action(ctx, sources, manifest, package, docs_option(ctx, "config", ""), "_dx_docs/" + ctx.label.name, pwsh, ctx.file._pwsh_script, ctx.executable._pwsh_extract)
    return docs_shard_groups(ctx, action.shard, groups = action.groups, package = package)

real_powershell_docs_aspect = aspect(
    implementation = _real_powershell_docs_aspect_impl,
    doc = "Puts the PowerShell docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("powershell"),
    attrs = {
        "_pwsh": attr.label(
            cfg = "exec",
            default = Label("@rules_powershell//powershell:current_pwsh_toolchain"),
        ),
        "_pwsh_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:powershell_extract"),
            executable = True,
        ),
        "_pwsh_script": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/powershell:extract.ps1"),
        ),
    },
    fragments = ["cpp"],
)

powershell_library_docs = docs_rule(real_powershell_docs_aspect)
