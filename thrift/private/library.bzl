"""The thrift_library rule."""

load("//core:stage.bzl", "stage_schemas")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//thrift/private/quality:checks.bzl", "THRIFT_SOURCE_SPECS")
load("//tools/docs/schema:aspect.bzl", "SCHEMA_DOCS_ATTRS")
load(":providers.bzl", "ThriftInfo")

visibility("private")

def _thrift_library_impl(ctx):
    return [
        DefaultInfo(files = depset(ctx.files.srcs)),
        stage_schemas(ctx, "thrift_library", "thrift", "_thrift_stage", "includes", ThriftInfo),
        dx_quality_sources(ctx.files.srcs, THRIFT_SOURCE_SPECS, str(ctx.label)),
    ]

thrift_library = rule(
    implementation = _thrift_library_impl,
    doc = "Owns Apache Thrift schemas for dx lint. Includes resolve only from deps, relative to the including file within its package or from the workspace root.",
    attrs = SCHEMA_DOCS_ATTRS | {
        "srcs": attr.label_list(allow_files = [".thrift"], doc = "Thrift schema files of this package."),
        "deps": attr.label_list(providers = [ThriftInfo], doc = "thrift_library targets whose schemas these include."),
    },
    provides = [ThriftInfo],
)
