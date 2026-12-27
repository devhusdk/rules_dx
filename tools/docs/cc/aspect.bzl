"""C, C++ and CUDA documentation shard aspect."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load(":shard.bzl", "cc_shard_action", "doxygen_available")

visibility(["//cc/private", "//core/quality/testdata", "//cuda/private"])

CC_DOCS_ATTRS = DOCS_ATTRS

_CC_DOCS_TOOLCHAIN = "@bazel_tools//tools/cpp:toolchain_type"

def _real_cc_docs_aspect_impl(target, ctx):
    if CcInfo not in target or DocsShardInfo in target or ctx.label.name.endswith("_upstream"):
        return []
    language = "cuda" if "cuda_library" in ctx.rule.kind else ("cc" if "cc_library" in ctx.rule.kind else None)
    if not language:
        return []
    headers = target[CcInfo].compilation_context.direct_public_headers
    if not headers or not doxygen_available(ctx.file._doxygen_binary):
        return []
    action = cc_shard_action(ctx, language, headers, docs_package(ctx), "_dx_docs/" + ctx.label.name, ctx.file._doxygen_binary, ctx.attr._doxygen[DefaultInfo].files, ctx.attr._cc_extract[DefaultInfo].files_to_run)
    groups = {"doxygen_xml": depset([action.xml]), "srcs_manifest": depset([action.manifest])}
    return docs_shard_groups(ctx, action.shard, groups)

real_cc_docs_aspect = aspect(
    implementation = _real_cc_docs_aspect_impl,
    doc = "Puts the C, C++ and CUDA docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("cc"),
    attrs = {
        "_cc_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_doxygen//:extract_or_none"),
        ),
        "_doxygen": attr.label(
            cfg = "exec",
            default = Label("@dx_doxygen//:tool"),
        ),
        "_doxygen_binary": attr.label(
            allow_single_file = True,
            cfg = "exec",
            default = Label("@dx_doxygen//:binary_or_marker"),
        ),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(_CC_DOCS_TOOLCHAIN, mandatory = False),
    ],
)

cc_library_docs = docs_rule(real_cc_docs_aspect)
