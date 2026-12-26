"""AsciiDoc source ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_checked")
load(":checks.bzl", "ASCIIDOC_CHECKS")
load(":library.bzl", _asciidoc_library = "asciidoc_library")

visibility(["//asciidoc"])

def asciidoc_library(name, **kwargs):
    """Owns the AsciiDoc files of one package for dx quality."""
    dx_declare_checked(_asciidoc_library, name = name, checks = ASCIIDOC_CHECKS, **kwargs)
