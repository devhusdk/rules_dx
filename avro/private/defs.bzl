"""Apache Avro schema ownership for dx quality."""

load("//avro/private/quality:checks.bzl", "AVRO_CHECKS")
load("//core:wrapper.bzl", "dx_declare_library")
load("//tools/docs/avro:aspect.bzl", "avro_library_docs")
load(":library.bzl", _avro_library = "avro_library")

visibility(["//avro", "//avro/tests"])

def avro_library(name, **kwargs):
    """Owns Apache Avro schemas for dx lint."""
    dx_declare_library(_avro_library, name = name, checks = AVRO_CHECKS, outputs = {"docs": avro_library_docs}, **kwargs)
