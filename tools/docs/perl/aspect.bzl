"""Perl documentation shard aspect."""

load("@rules_perl//perl:defs.bzl", _PerlInfo = "PerlInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/perl:shard.bzl", "perl_shard_action")

visibility(["//core/quality/testdata", "//perl/private"])

PERL_DOCS_ATTRS = DOCS_ATTRS

_PERL_TOOLCHAIN = "@rules_perl//perl:exec_toolchain_type"

def _perl_docs_shard(target, ctx):
    if _PerlInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    own = [f for f in getattr(ctx.rule.files, "srcs", []) if f.extension in ("pm", "pl")]
    if not own:
        return None
    return perl_shard_action(ctx, own, docs_package(ctx), "_dx_docs/" + ctx.label.name, ctx.file._perl_driver, ctx.executable._perl_extract)

def _real_perl_docs_aspect_impl(target, ctx):
    action = _perl_docs_shard(target, ctx)
    return docs_shard_groups(ctx, action.shard, groups = action.groups) if action else []

real_perl_docs_aspect = aspect(
    implementation = _real_perl_docs_aspect_impl,
    doc = "Puts the Perl docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("perl"),
    attrs = {
        "_perl_driver": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/perl:pod_dump.pl"),
        ),
        "_perl_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:perl_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(_PERL_TOOLCHAIN, mandatory = False),
    ],
)

perl_library_docs = docs_rule(real_perl_docs_aspect)
