"""Cap'n Proto schema ownership for dx quality."""

load("//core:stage.bzl", "stage_own", "stage_schemas")
load("//core:wrapper.bzl", "dx_quality_sources")
load(":providers.bzl", "CapnprotoInfo")

visibility(["//capnproto", "//capnproto/tests"])

_STD_MARKER = "/src/capnp/"

_STD_JAVA_MARKER = "/schema/capnp/"

def std_import_path(short_path):
    """Maps a bundled schema's short_path to its import path under /capnp/."""
    for marker in (_STD_MARKER, _STD_JAVA_MARKER):
        at = short_path.rfind(marker)
        if at >= 0:
            return "capnp/" + short_path[at + len(marker):]
    fail("not a bundled capnp schema: " + short_path)

def _std_stage_impl(ctx):
    entries = [struct(path = std_import_path(f.short_path), file = f) for f in ctx.files.srcs]
    stage = stage_own(ctx, "_capnp_std", entries)
    return [CapnprotoInfo(
        stage_roots = depset([stage.root]),
        staged = depset(stage.staged),
        transitive_srcs = depset(),
        transitive_imports = depset([struct(path = e.path, file = e.file, staged = link) for e, link in zip(entries, stage.staged)]),
    )]

capnproto_std_stage = rule(
    implementation = _std_stage_impl,
    doc = "Stages the bundled Cap'n Proto schemas under their /capnp/ import paths.",
    attrs = {
        "srcs": attr.label_list(allow_files = [".capnp"], doc = "The bundled schemas."),
    },
    provides = [CapnprotoInfo],
)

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
            direct_deps = [str(dep.label) for dep in ctx.attr.deps],
        ),
        dx_quality_sources(ctx.files.srcs, [("capnp", ["capnp"])], str(ctx.label)),
    ]

capnproto_library = rule(
    implementation = _capnp_library_impl,
    doc = "Owns Cap'n Proto schemas for dx lint. Imports resolve only from deps, relative to the importing file within its package or from the workspace root, plus the bundled /capnp/*.capnp schemas.",
    attrs = {
        "srcs": attr.label_list(allow_files = [".capnp"], doc = "Cap'n Proto schema files of this package."),
        "deps": attr.label_list(providers = [CapnprotoInfo], doc = "capnproto_library targets whose schemas these import."),
        "_std": attr.label(default = Label("//capnproto/private:std_stage"), providers = [CapnprotoInfo]),
    },
    provides = [CapnprotoInfo],
)
