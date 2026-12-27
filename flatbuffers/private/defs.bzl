"""FlatBuffers schema ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_library")
load("//core/testing:providers.bzl", "display_label")
load("//flatbuffers/private/quality:checks.bzl", "FLATBUFFERS_CHECKS")
load("//tools/docs/schema:aspect.bzl", "flatbuffers_library_docs")
load(":library.bzl", _flatbuffers_library = "flatbuffers_library")
load(":providers.bzl", "FlatBuffersInfo")

visibility(["//flatbuffers", "//flatbuffers/tests"])

def flatbuffers_library(name, **kwargs):
    """Owns FlatBuffers schemas for dx lint. Includes resolve only from deps or the including file's directory."""
    dx_declare_library(_flatbuffers_library, name = name, checks = FLATBUFFERS_CHECKS, outputs = {"docs": flatbuffers_library_docs}, **kwargs)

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
