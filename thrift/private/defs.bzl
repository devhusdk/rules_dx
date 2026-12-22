"""Apache Thrift schema ownership for dx quality."""

load("//core:stage.bzl", "stage_schemas")
load("//core:wrapper.bzl", "dx_quality_sources")

visibility(["//core/quality", "//thrift", "//thrift/tests"])

ThriftInfo = provider(
    doc = "Thrift schemas of one library and its transitive dependencies.",
    fields = {
        "direct_srcs": "List[File]: schemas owned by this library.",
        "direct_staged": "List[File]: the staged copy of each of direct_srcs, in the same order.",
        "stage_root": "string: exec path of the include root direct_staged lives under.",
        "stage_roots": "depset[string]: include roots of this library and every dependency.",
        "staged": "depset[File]: staged schemas under stage_roots.",
        "transitive_srcs": "depset[File]: schemas of this library and every dependency.",
        "transitive_imports": "depset[struct(path, file, staged)]: every schema an include can reach, with its path from the include root and its staged copy.",
    },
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
