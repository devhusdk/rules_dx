"""The avro_library rule."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//avro/private/quality:checks.bzl", "AVRO_SOURCE_SPECS")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//tools/docs/avro:aspect.bzl", "AVRO_DOCS_ATTRS")
load(":providers.bzl", "AvroInfo")

visibility("private")

_SOURCE_EXTS = LANGS["avro"]["quality"]["file_extensions"]

def _avro_library_impl(ctx):
    direct = ctx.files.srcs
    transitive = depset(
        direct,
        order = "topological",
        transitive = [dep[AvroInfo].transitive_srcs for dep in ctx.attr.deps],
    )
    return [
        DefaultInfo(files = depset(direct)),
        AvroInfo(
            direct_srcs = direct,
            transitive_srcs = transitive,
        ),
        dx_quality_sources(direct, AVRO_SOURCE_SPECS, str(ctx.label)),
    ]

avro_library = rule(
    implementation = _avro_library_impl,
    doc = "Owns Apache Avro schemas for dx lint.",
    attrs = AVRO_DOCS_ATTRS | {
        "srcs": attr.label_list(allow_files = _SOURCE_EXTS, doc = "Avro schema files of this package."),
        "deps": attr.label_list(providers = [AvroInfo], doc = "avro_library targets whose schemas these import."),
        "cc_namespace": attr.string(doc = "C++ namespace of the types avro_cc_library generates for these schemas."),
    },
    provides = [AvroInfo],
)
