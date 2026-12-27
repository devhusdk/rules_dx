"""Dart documentation shard aspect."""

load("@rules_dart//dart:providers.bzl", _DartInfo = "DartInfo")
load("//core:rlocation.bzl", "repo_relative_path")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/dart:defs.bzl", "dart_shard_action")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")

visibility(["//core/quality/testdata", "//dart/private", "//flutter/private"])

DART_DOCS_ATTRS = DOCS_ATTRS

_DART_TOOLCHAIN = "@rules_dart//dart:exec_tools_toolchain_type"

def _real_dart_docs_aspect_impl(target, ctx):
    if _DartInfo not in target or DocsShardInfo in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary") or ctx.label.name.endswith("_upstream"):
        return []
    info = target[_DartInfo]
    if not info.packages:
        return []
    own = info.packages[0]
    root = own.package_root + "/lib/" if own.package_root else "lib/"
    if ctx.toolchains[_DART_TOOLCHAIN] == None or not [f for f in info.srcs if repo_relative_path(f.short_path).startswith(root) and f.extension == "dart"]:
        return []
    package = docs_option(ctx, "package", own.package_name)
    action = dart_shard_action(ctx, info, package, "_dx_docs/" + ctx.label.name, ctx.executable._dart_doc, ctx.executable._dart_extract)
    return docs_shard_groups(ctx, action.shard, package = package)

real_dart_docs_aspect = aspect(
    implementation = _real_dart_docs_aspect_impl,
    doc = "Puts the Dart docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("dart"),
    attrs = {
        "_dart_doc": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:dart_doc"),
            executable = True,
        ),
        "_dart_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:dart_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(_DART_TOOLCHAIN, mandatory = False),
    ],
)

dart_library_docs = docs_rule(real_dart_docs_aspect)
