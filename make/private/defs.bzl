"""Make source ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_checked")
load("//make/private/quality:checks.bzl", "MAKE_CHECKS")
load(":library.bzl", _make_library = "make_library")

visibility(["//make"])

def make_library(name, **kwargs):
    """Owns the Makefiles of one package for dx lint (checkmake) and dx format (mbake)."""
    dx_declare_checked(_make_library, name = name, checks = MAKE_CHECKS, **kwargs)
