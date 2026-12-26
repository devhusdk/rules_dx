"""reStructuredText source ownership for dx quality."""

load("//core:wrapper.bzl", "dx_source_library")

visibility(["//rst"])

rst_library = dx_source_library(
    "rst",
    ["rst", "rest"],
    "reStructuredText",
)
