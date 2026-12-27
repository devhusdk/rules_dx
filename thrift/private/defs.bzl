"""Apache Thrift schema ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_library")
load("//thrift/private/quality:checks.bzl", "THRIFT_CHECKS")
load("//tools/docs/schema:aspect.bzl", "thrift_library_docs")
load(":library.bzl", _thrift_library = "thrift_library")

visibility(["//thrift", "//thrift/tests"])

def thrift_library(name, **kwargs):
    """Owns Apache Thrift schemas for dx lint. Includes resolve only from deps, relative to the including file within its package or from the workspace root."""
    dx_declare_library(_thrift_library, name = name, checks = THRIFT_CHECKS, outputs = {"docs": thrift_library_docs}, **kwargs)
