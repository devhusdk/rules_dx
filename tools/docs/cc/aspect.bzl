"""C, C++, CUDA, Objective-C and Qt documentation shard aspect."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load(":shard.bzl", "cc_shard_action", "doxygen_available")

visibility(["//cc/private", "//core/quality/testdata", "//cuda/private", "//qt/private"])

CC_DOCS_ATTRS = DOCS_ATTRS

_CC_DOCS_TOOLCHAIN = "@bazel_tools//tools/cpp:toolchain_type"

_KIND_DIALECTS = {
    "cuda_library": "cuda",
    "objc_library": "objc",
    "qt_library": "qt",
    "cc_library": "cc",
}

def _dialect(kind):
    """Returns the dialect a rule kind declares its headers in, or None for a kind with no documented headers."""
    for name, dialect in _KIND_DIALECTS.items():
        if name in kind:
            return dialect
    return None

def _public_headers(target, ctx, dialect):
    """Returns the headers the library declares, without the ones Qt generates."""
    if dialect == "qt":
        return ctx.rule.files.hdrs + ctx.rule.files.moc_hdrs
    return target[CcInfo].compilation_context.direct_public_headers

def _real_cc_docs_aspect_impl(target, ctx):
    if CcInfo not in target or DocsShardInfo in target or ctx.label.name.endswith("_upstream"):
        return []
    dialect = _dialect(ctx.rule.kind)
    if not dialect:
        return []
    headers = _public_headers(target, ctx, dialect)
    if not headers or not doxygen_available(helper_target(ctx.attr._doxygen_binary).files.to_list()[0]):
        return []
    action = cc_shard_action(ctx, dialect, headers, docs_package(ctx), "_dx_docs/" + ctx.label.name, helper_target(ctx.attr._doxygen_binary).files.to_list()[0], helper_target(ctx.attr._doxygen).files, helper_target(ctx.attr._cc_extract).files_to_run)
    groups = {"doxygen_xml": depset([action.xml]), "srcs_manifest": depset([action.manifest])}
    return docs_shard_groups(ctx, action.shard, groups)

real_cc_docs_aspect = aspect(
    implementation = _real_cc_docs_aspect_impl,
    doc = "Puts the C, C++, CUDA, Objective-C and Qt docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("cc"),
    attrs = {
        "_cc_extract": helper_attr("cc_extract"),
        "_doxygen": helper_attr("doxygen_files"),
        "_doxygen_binary": helper_attr("doxygen"),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(_CC_DOCS_TOOLCHAIN, mandatory = False),
    ],
)

cc_library_docs = docs_rule(real_cc_docs_aspect)
