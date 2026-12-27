"""The flatbuffers_library rule."""

load("//core:stage.bzl", "stage_schemas")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//flatbuffers/private/quality:checks.bzl", "FLATBUFFERS_SOURCE_SPECS")
load("//tools/docs/schema:aspect.bzl", "SCHEMA_DOCS_ATTRS")
load(":providers.bzl", "FlatBuffersInfo")

visibility("private")

def _flatbuffers_library_impl(ctx):
    return [
        DefaultInfo(files = depset(ctx.files.srcs)),
        stage_schemas(ctx, "flatbuffers_library", "flatbuffers", "_fbs_stage", "includes", FlatBuffersInfo),
        dx_quality_sources(ctx.files.srcs, FLATBUFFERS_SOURCE_SPECS, str(ctx.label)),
    ]

flatbuffers_library = rule(
    implementation = _flatbuffers_library_impl,
    doc = "Owns FlatBuffers schemas for dx lint. Includes resolve only from deps or the including file's directory.",
    attrs = SCHEMA_DOCS_ATTRS | {
        "srcs": attr.label_list(allow_files = [".fbs"], doc = "FlatBuffers schema files of this package."),
        "deps": attr.label_list(providers = [FlatBuffersInfo], doc = "flatbuffers_library targets whose schemas these include."),
    },
    provides = [FlatBuffersInfo],
)
