"""Kotlin documentation shard aspect."""

load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "docs_rule")
load("//tools/docs/jvm:shard.bzl", "JAVA_TOOLCHAIN", "JVM_DOCS_ATTRS", "JVM_DOCS_ATTR_ASPECTS", "KOTLIN_TOOLCHAIN", "jvm_docs_aspect_result")

visibility(["//core/quality/testdata", "//kotlin/private"])

KOTLIN_DOCS_ATTRS = JVM_DOCS_ATTRS

def _real_kotlin_docs_aspect_impl(target, ctx):
    if ctx.toolchains[KOTLIN_TOOLCHAIN] == None:
        return []
    return jvm_docs_aspect_result(target, ctx, "kotlin")

real_kotlin_docs_aspect = aspect(
    implementation = _real_kotlin_docs_aspect_impl,
    attr_aspects = JVM_DOCS_ATTR_ASPECTS,
    doc = "Puts the Kotlin docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("jvm"),
    attrs = {
        "_jvm_convert": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:jvm_convert"),
            executable = True,
        ),
        "_kotlin_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//:dokka_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(JAVA_TOOLCHAIN, mandatory = False),
        config_common.toolchain_type(KOTLIN_TOOLCHAIN, mandatory = False),
    ],
)

kotlin_library_docs = docs_rule(real_kotlin_docs_aspect)
