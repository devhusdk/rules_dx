"""Scala documentation shard aspect."""

load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "docs_rule")
load("//tools/docs/jvm:shard.bzl", "JAVA_TOOLCHAIN", "JVM_DOCS_ATTRS", "JVM_DOCS_ATTR_ASPECTS", "jvm_docs_aspect_result")
load(":version.bzl", "SCALA_VERSION_ATTRS", "unsupported_scala_version")

visibility(["//core/quality/testdata", "//scala/private", "//tools/docs/jvm"])

SCALA_DOCS_ATTRS = JVM_DOCS_ATTRS

def _real_scala_docs_aspect_impl(target, ctx):
    if unsupported_scala_version(ctx):
        return []
    return jvm_docs_aspect_result(target, ctx, "scala")

real_scala_docs_aspect = aspect(
    implementation = _real_scala_docs_aspect_impl,
    attr_aspects = JVM_DOCS_ATTR_ASPECTS,
    doc = "Puts the Scala docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("jvm"),
    attrs = SCALA_VERSION_ATTRS | {
        "_jvm_convert": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:jvm_convert"),
            executable = True,
        ),
        "_scala_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//:scaladoc_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(JAVA_TOOLCHAIN, mandatory = False),
    ],
)

scala_library_docs = docs_rule(real_scala_docs_aspect)
