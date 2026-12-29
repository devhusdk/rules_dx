"""The rego_library rule."""

load("//core:wrapper.bzl", "dx_quality_sources")
load("//rego/private/quality:checks.bzl", "REGO_SOURCE_SPECS")
load(":providers.bzl", "RegoInfo")
load(":version.bzl", "REGO_VERSION_ATTR", "rego_version_of")

visibility("private")

def _rego_library_impl(ctx):
    rego_version = rego_version_of(ctx, RegoInfo)
    transitive_srcs = depset(
        ctx.files.srcs,
        transitive = [dep[RegoInfo].transitive_srcs for dep in ctx.attr.deps],
    )
    transitive_data = depset(
        ctx.files.data,
        transitive = [dep[RegoInfo].transitive_data for dep in ctx.attr.deps],
    )
    return [
        DefaultInfo(files = depset(transitive = [transitive_srcs, transitive_data])),
        RegoInfo(rego_version = rego_version, transitive_srcs = transitive_srcs, transitive_data = transitive_data),
        dx_quality_sources(ctx.files.srcs, REGO_SOURCE_SPECS, str(ctx.label)),
        coverage_common.instrumented_files_info(ctx, source_attributes = ["srcs"], dependency_attributes = ["deps"], extensions = ["rego"]),
    ]

rego_library = rule(
    implementation = _rego_library_impl,
    doc = "Owns the Rego files of one package for dx quality.",
    attrs = {
        "srcs": attr.label_list(allow_files = [".rego"], doc = "Rego files of this package."),
        "data": attr.label_list(allow_files = [".json", ".yaml", ".yml"], doc = "Data files loaded with the Rego files; not checked by dx quality."),
        "deps": attr.label_list(providers = [RegoInfo], doc = "Rego libraries this package depends on."),
        "rego_version": REGO_VERSION_ATTR,
    },
)
