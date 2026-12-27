"""Providers of the Cap'n Proto rules."""

load("//core:stage.bzl", "SCHEMA_INFO_FIELDS")

visibility(["//capnproto", "//capnproto/private/quality", "//capnproto/tests", "//tools/docs/schema"])

CapnprotoInfo = provider(
    doc = "Cap'n Proto schemas of one library and its transitive dependencies.",
    fields = SCHEMA_INFO_FIELDS,
)
