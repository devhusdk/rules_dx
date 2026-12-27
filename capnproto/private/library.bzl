"""The capnproto_library rule."""

load("//capnproto/private/quality:checks.bzl", "CAPNPROTO_SOURCE_SPECS")
load("//core:stage.bzl", "stage_schemas")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//tools/docs/schema:aspect.bzl", "SCHEMA_DOCS_ATTRS")
load(":providers.bzl", "CapnprotoInfo")

visibility("private")

def _capnp_library_impl(ctx):
    return [
        DefaultInfo(files = depset(ctx.files.srcs)),
        stage_schemas(
            ctx,
            "capnproto_library",
            "capnp",
            "_capnp_stage",
            "imports",
            CapnprotoInfo,
            implicit_deps = [ctx.attr._std[CapnprotoInfo]],
        ),
        dx_quality_sources(ctx.files.srcs, CAPNPROTO_SOURCE_SPECS, str(ctx.label)),
    ]

capnproto_library = rule(
    implementation = _capnp_library_impl,
    doc = "Owns Cap'n Proto schemas for dx lint. Imports resolve only from deps, relative to the importing file within its package or from the workspace root, plus the bundled /capnp/*.capnp schemas.",
    attrs = SCHEMA_DOCS_ATTRS | {
        "srcs": attr.label_list(allow_files = [".capnp"], doc = "Cap'n Proto schema files of this package."),
        "deps": attr.label_list(providers = [CapnprotoInfo], doc = "capnproto_library targets whose schemas these import."),
        "_std": attr.label(default = Label("//capnproto/private:std_stage"), providers = [CapnprotoInfo]),
    },
    provides = [CapnprotoInfo],
)
