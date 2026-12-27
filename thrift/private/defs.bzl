"""Apache Thrift schema ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_checked")
load("//thrift/private/quality:checks.bzl", "THRIFT_CHECKS")
load(":library.bzl", _thrift_library = "thrift_library")

visibility(["//thrift", "//thrift/tests"])

def thrift_library(name, **kwargs):
    """Owns Apache Thrift schemas for dx lint. Includes resolve only from deps, relative to the including file within its package or from the workspace root."""
    dx_declare_checked(_thrift_library, name = name, checks = THRIFT_CHECKS, **kwargs)
