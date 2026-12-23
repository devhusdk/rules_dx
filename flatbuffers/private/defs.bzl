"""FlatBuffers schema ownership for dx quality."""

load("//core:stage.bzl", "SCHEMA_INFO_FIELDS", "stage_schemas")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/testing:providers.bzl", "display_label")

visibility(["//flatbuffers", "//flatbuffers/private/quality", "//flatbuffers/tests"])

FlatBuffersInfo = provider(
    doc = "FlatBuffers schemas of one library and its transitive dependencies.",
    fields = SCHEMA_INFO_FIELDS,
)

def _flatbuffers_library_impl(ctx):
    return [
        DefaultInfo(files = depset(ctx.files.srcs)),
        stage_schemas(ctx, "flatbuffers_library", "flatbuffers", "_fbs_stage", "includes", FlatBuffersInfo),
        dx_quality_sources(ctx.files.srcs, [("flatbuffers", ["fbs"])], str(ctx.label)),
    ]

flatbuffers_library = rule(
    implementation = _flatbuffers_library_impl,
    doc = "Owns FlatBuffers schemas for dx lint. Includes resolve only from deps or the including file's directory.",
    attrs = {
        "srcs": attr.label_list(allow_files = [".fbs"], doc = "FlatBuffers schema files of this package."),
        "deps": attr.label_list(providers = [FlatBuffersInfo], doc = "flatbuffers_library targets whose schemas these include."),
    },
    provides = [FlatBuffersInfo],
)

def resolve_root(rule_kind, label, library_target, root_file):
    """Returns the entry in direct_imports of the root schema of a flatbuffers_library."""
    owned = library_target[FlatBuffersInfo].direct_imports
    if root_file == None:
        if len(owned) != 1:
            fail(
                rule_kind + " " + display_label(label) + ": root is required because " +
                display_label(library_target.label) + " owns " + str(len(owned)) + " schemas (want exactly one root)",
            )
        return owned[0]
    for entry in owned:
        if entry.file == root_file:
            return entry
    fail(
        rule_kind + " " + display_label(label) + ": root " + root_file.short_path +
        " is not owned by " + display_label(library_target.label),
    )
