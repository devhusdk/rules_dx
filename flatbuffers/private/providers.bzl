"""Providers of the FlatBuffers rules."""

load("//core:stage.bzl", "SCHEMA_INFO_FIELDS")

visibility(["//flatbuffers", "//flatbuffers/private/quality", "//flatbuffers/tests", "//tools/docs/schema"])

FlatBuffersInfo = provider(
    doc = "FlatBuffers schemas of one library and its transitive dependencies.",
    fields = SCHEMA_INFO_FIELDS,
)
