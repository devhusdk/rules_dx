"""Providers of the Cap'n Proto rules."""

load("//core:stage.bzl", "SCHEMA_INFO_FIELDS")

visibility(["//capnproto", "//capnproto/private/quality", "//capnproto/tests"])

CapnprotoInfo = provider(
    doc = "Cap'n Proto schemas of one library and its transitive dependencies.",
    fields = {
        "direct_deps": "List[string]: labels of the capnproto_library targets named in deps.",
    } | SCHEMA_INFO_FIELDS,
)
