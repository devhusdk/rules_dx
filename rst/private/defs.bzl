"""reStructuredText source ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_checked")
load(":checks.bzl", "RST_CHECKS")
load(":library.bzl", _rst_library = "rst_library")

visibility(["//rst"])

def rst_library(name, **kwargs):
    """Owns the reStructuredText files of one package for dx quality."""
    dx_declare_checked(_rst_library, name = name, checks = RST_CHECKS, **kwargs)
