"""Apache Avro schema ownership for dx quality."""

load(":library.bzl", _avro_library = "avro_library")

visibility(["//avro", "//avro/tests"])

def avro_library(name, **kwargs):
    """Owns Apache Avro schemas for dx lint."""
    _avro_library(name = name, **kwargs)
