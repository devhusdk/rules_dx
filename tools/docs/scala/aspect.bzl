"""Scala documentation shard aspect."""

load("//core/quality:quality_tool.bzl", "helper_attr")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "docs_rule")
load("//tools/docs/jvm:shard.bzl", "JAVA_TOOLCHAIN", "jvm_docs_aspect_result")
load("//tools/docs/scala:version.bzl", "SCALA_VERSION_ATTRS", "unsupported_scala_version")

visibility(["//core/quality/testdata", "//scala/private", "//tools/docs/jvm"])

SCALA_DOCS_ATTRS = DOCS_ATTRS

def _real_scala_docs_aspect_impl(target, ctx):
    if unsupported_scala_version(ctx):
        return []
    return jvm_docs_aspect_result(target, ctx, "scala")

real_scala_docs_aspect = aspect(
    implementation = _real_scala_docs_aspect_impl,
    doc = "Puts the Scala docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("jvm"),
    attrs = SCALA_VERSION_ATTRS | {
        "_jvm_convert": helper_attr("jvm_convert"),
        "_scala_extract": helper_attr("scaladoc_extract"),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(JAVA_TOOLCHAIN, mandatory = False),
    ],
)

scala_library_docs = docs_rule(real_scala_docs_aspect)
