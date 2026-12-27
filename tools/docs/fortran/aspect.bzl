"""Fortran documentation shard aspect."""

load("@rules_fortran//fortran:defs.bzl", _FortranInfo = "FortranInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/fortran:shard.bzl", "FORTRAN_SOURCE_EXTENSIONS", "fortran_shard_action")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")

visibility(["//core/quality/testdata", "//fortran/private"])

FORTRAN_DOCS_ATTRS = DOCS_ATTRS

def _fortran_docs_shard(target, ctx):
    if _FortranInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    own = [f for f in getattr(ctx.rule.files, "srcs", []) if f.extension in FORTRAN_SOURCE_EXTENSIONS]
    if not own:
        return None
    return fortran_shard_action(ctx, own, docs_package(ctx), "_dx_docs/" + ctx.label.name, ctx.executable._ford_driver, ctx.executable._fortran_extract)

def _real_fortran_docs_aspect_impl(target, ctx):
    action = _fortran_docs_shard(target, ctx)
    return docs_shard_groups(ctx, action.shard, groups = action.groups) if action else []

real_fortran_docs_aspect = aspect(
    implementation = _real_fortran_docs_aspect_impl,
    doc = "Puts the Fortran docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("fortran"),
    attrs = {
        "_ford_driver": attr.label(
            cfg = "exec",
            default = Label("//core/quality/tools/python:ford_dump"),
            executable = True,
        ),
        "_fortran_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:fortran_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
)

fortran_library_docs = docs_rule(real_fortran_docs_aspect)
