"""Apache Thrift schema ownership for dx quality."""

load(":library.bzl", _thrift_library = "thrift_library")

visibility(["//thrift", "//thrift/tests"])

def thrift_library(name, **kwargs):
    """Owns Apache Thrift schemas for dx lint. Includes resolve only from deps, relative to the including file within its package or from the workspace root."""
    _thrift_library(name = name, **kwargs)
