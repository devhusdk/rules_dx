"""The make_library rule."""

load("//core/quality:sources.bzl", "named_source_library")

visibility(["//make/private/quality"])

MAKE = "make"

make_library = named_source_library(
    MAKE,
    doc = "Owns the Makefiles of one package for dx lint (checkmake) and dx format (mbake).",
    srcs_doc = "Makefiles of this package: Makefile, makefile, GNUmakefile or *.mk.",
)
