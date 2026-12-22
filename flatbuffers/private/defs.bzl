"""FlatBuffers schema ownership for dx quality."""

load("//core:stage.bzl", "stage_schemas")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/testing:providers.bzl", "display_label")

visibility(["//core/quality", "//flatbuffers", "//flatbuffers/tests"])

FlatBuffersInfo = provider(
    doc = "FlatBuffers schemas of one library and its transitive dependencies.",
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
    """Picks the root schema of a flatbuffers_library."""
    owned = library_target[FlatBuffersInfo].direct_srcs
    if root_file == None:
        if len(owned) != 1:
            fail(
                rule_kind + " " + display_label(label) + ": root is required because " +
                display_label(library_target.label) + " owns " + str(len(owned)) + " schemas (want exactly one root)",
            )
        return owned[0]
    if root_file not in owned:
        fail(
            rule_kind + " " + display_label(label) + ": root " + root_file.short_path +
            " is not owned by " + display_label(library_target.label),
        )
    return root_file
