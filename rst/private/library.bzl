"""The rst_library rule."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

rst_library = dx_source_library(
    "rst",
    ["rst", "rest"],
    "reStructuredText",
)
