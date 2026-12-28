"""The api_spec_library rule."""

load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/quality:sources.bzl", "SCHEMAS_ATTRS")
load("//tools/docs/schema:aspect.bzl", "SCHEMA_DOCS_ATTRS")
load(":providers.bzl", "ApiSpecInfo")

visibility("private")

API_SPEC = "api_spec"

API_SPEC_REF = "api_spec_ref"

def _api_spec_library_impl(ctx):
    files = depset(
        ctx.files.srcs + ctx.files.refs + ctx.files.data,
        transitive = [dep[ApiSpecInfo].files for dep in ctx.attr.deps],
    )
    return [
        DefaultInfo(files = files),
        ApiSpecInfo(files = files, roots = ctx.files.srcs),
        dx_quality_sources(ctx.files.srcs, [
            (API_SPEC, ["yaml", "yml", "json"]),
            (API_SPEC_REF, ["yaml", "yml", "json"], [], ctx.files.refs),
        ], str(ctx.label)),
    ]

api_spec_library = rule(
    implementation = _api_spec_library_impl,
    doc = "Owns the OpenAPI and AsyncAPI documents of one package for dx quality.",
    attrs = SCHEMAS_ATTRS | SCHEMA_DOCS_ATTRS | {
        "srcs": attr.label_list(allow_files = [".yaml", ".yml", ".json"], doc = "Root OpenAPI or AsyncAPI documents to lint."),
        "refs": attr.label_list(allow_files = [".yaml", ".yml", ".json"], doc = "Files the roots reach through relative $ref."),
        "data": attr.label_list(allow_files = True, doc = "Files that are not YAML or JSON and that a $ref names."),
        "deps": attr.label_list(providers = [ApiSpecInfo], doc = "Spec libraries the roots reach through relative $ref."),
    },
)
