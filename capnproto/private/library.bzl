"""The capnproto_library rule."""

load("@bazel_skylib//lib:paths.bzl", "paths")
load("//capnproto/private/quality:checks.bzl", "CAPNPROTO_SOURCE_SPECS")
load("//core:stage.bzl", "check_schema_imports", "stage_own", "stage_schemas")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//tools/docs/schema:aspect.bzl", "SCHEMA_DOCS_ATTRS")
load(":providers.bzl", "CapnprotoInfo")

visibility("private")

def _strip_prefix(ctx):
    """Returns the directory strip_import_prefix names, from the workspace root and with a trailing slash, or an empty string for the root."""
    prefix = ctx.attr.strip_import_prefix
    if not paths.is_normalized(prefix):
        fail("should be normalized (without uplevel references or '.' path segments)", attr = "strip_import_prefix")
    root = prefix[1:] if paths.is_absolute(prefix) else paths.join(ctx.label.package, prefix)
    root = root.removesuffix("/")
    return root + "/" if root else ""

def _stage_stripped(ctx, prefix, std):
    """Stages the srcs at their paths below prefix, in an import root of this target."""
    for src in ctx.files.srcs:
        if not src.short_path.startswith(prefix):
            fail(".capnp file '%s' is not under the specified strip prefix '%s'" % (src.short_path, prefix))
    own = stage_own(
        ctx,
        "_capnp_strip/" + ctx.label.name,
        [struct(path = src.short_path.removeprefix(prefix), file = src) for src in ctx.files.srcs],
    )
    deps = [std] + [dep[CapnprotoInfo] for dep in ctx.attr.deps]
    return CapnprotoInfo(
        direct_deps = [str(dep.label) for dep in ctx.attr.deps],
        direct_srcs = ctx.files.srcs,
        direct_imports = own,
        staged = depset([entry.staged for entry in own], transitive = [dep.staged for dep in deps]),
        transitive_srcs = depset(ctx.files.srcs, transitive = [dep.transitive_srcs for dep in deps]),
        transitive_imports = depset(own, transitive = [dep.transitive_imports for dep in deps]),
    )

def _capnp_library_impl(ctx):
    prefix = _strip_prefix(ctx)
    std = ctx.attr._std[CapnprotoInfo]
    if prefix:
        info = _stage_stripped(ctx, prefix, std)
    else:
        info = stage_schemas(ctx, "capnproto_library", "capnp", "_capnp_stage", "imports", CapnprotoInfo, implicit_deps = [std])
    check_schema_imports(ctx, "capnp", [info])
    return [
        DefaultInfo(files = depset(ctx.files.srcs)),
        info,
        dx_quality_sources(ctx.files.srcs, CAPNPROTO_SOURCE_SPECS, str(ctx.label)),
    ]

capnproto_library = rule(
    implementation = _capnp_library_impl,
    doc = "Owns Cap'n Proto schemas for dx lint. Imports resolve only from deps, relative to the importing file within its package or from the workspace root or strip_import_prefix, plus the bundled /capnp/*.capnp schemas.",
    attrs = SCHEMA_DOCS_ATTRS | {
        "srcs": attr.label_list(allow_files = [".capnp"], doc = "Cap'n Proto schema files of this package."),
        "deps": attr.label_list(providers = [CapnprotoInfo], doc = "capnproto_library targets whose schemas these import."),
        "strip_import_prefix": attr.string(default = "/", doc = "Directory removed from the import paths of the schemas. '/include' starts at the workspace root, 'include' at the package. Every schema must be below it."),
        "_std": attr.label(default = Label("//capnproto/private:std_stage"), providers = [CapnprotoInfo]),
    },
    provides = [CapnprotoInfo],
)
