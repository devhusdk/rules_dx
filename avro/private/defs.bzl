"""Apache Avro schema ownership for dx quality."""

load("//avro/private/quality:checks.bzl", "AVRO_CHECKS")
load("//core:wrapper.bzl", "dx_declare_checked")
load(":library.bzl", _avro_library = "avro_library")

visibility(["//avro", "//avro/tests"])

def avro_library(name, **kwargs):
    """Owns Apache Avro schemas for dx lint."""
    dx_declare_checked(_avro_library, name = name, checks = AVRO_CHECKS, **kwargs)
