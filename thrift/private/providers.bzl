"""Providers of the Thrift rules."""

load("//core:stage.bzl", "SCHEMA_INFO_FIELDS")

visibility(["//thrift", "//thrift/private/quality", "//thrift/tests", "//tools/docs/schema"])

ThriftInfo = provider(
    doc = "Thrift schemas of one library and its transitive dependencies.",
    fields = SCHEMA_INFO_FIELDS,
)
