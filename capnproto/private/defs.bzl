"""Cap'n Proto schema ownership for dx quality."""

load("//capnproto/private/quality:checks.bzl", "CAPNPROTO_CHECKS")
load("//core:stage.bzl", "stage_own")
load("//core:wrapper.bzl", "dx_declare_library")
load("//tools/docs/schema:aspect.bzl", "capnproto_library_docs")
load(":library.bzl", _capnproto_library = "capnproto_library")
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
    staged = stage_own(ctx, "_capnp_std", entries)
    return [CapnprotoInfo(
        staged = depset([entry.staged for entry in staged]),
        transitive_srcs = depset(),
        transitive_imports = depset(staged),
    )]

capnproto_std_stage = rule(
    implementation = _std_stage_impl,
    doc = "Stages the bundled Cap'n Proto schemas under their /capnp/ import paths.",
    attrs = {
        "srcs": attr.label_list(allow_files = [".capnp"], doc = "The bundled schemas."),
    },
    provides = [CapnprotoInfo],
)

def capnproto_library(name, **kwargs):
    """Owns Cap'n Proto schemas for dx lint. Imports resolve only from deps, relative to the importing file within its package or from the workspace root or strip_import_prefix, plus the bundled /capnp/*.capnp schemas."""
    dx_declare_library(_capnproto_library, name = name, checks = CAPNPROTO_CHECKS, outputs = {"docs": capnproto_library_docs}, **kwargs)
