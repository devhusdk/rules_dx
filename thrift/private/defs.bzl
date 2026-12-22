"""Apache Thrift schema ownership for dx quality."""

load("//core:stage.bzl", "SCHEMA_INFO_FIELDS", "stage_schemas")
load("//core:wrapper.bzl", "dx_quality_sources")

visibility(["//thrift", "//thrift/private/quality", "//thrift/tests"])

ThriftInfo = provider(
    doc = "Thrift schemas of one library and its transitive dependencies.",
    fields = SCHEMA_INFO_FIELDS,
)

def _thrift_library_impl(ctx):
    return [
        DefaultInfo(files = depset(ctx.files.srcs)),
        stage_schemas(ctx, "thrift_library", "thrift", "_thrift_stage", "includes", ThriftInfo),
        dx_quality_sources(ctx.files.srcs, [("thrift", ["thrift"])], str(ctx.label)),
    ]

thrift_library = rule(
    implementation = _thrift_library_impl,
    doc = "Owns Apache Thrift schemas for dx lint. Includes resolve only from deps, relative to the including file within its package or from the workspace root.",
    attrs = {
        "srcs": attr.label_list(allow_files = [".thrift"], doc = "Thrift schema files of this package."),
        "deps": attr.label_list(providers = [ThriftInfo], doc = "thrift_library targets whose schemas these include."),
    },
    provides = [ThriftInfo],
)
