"""The rst_library rule."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

RST = "rst"

rst_library = dx_source_library(
    RST,
    ["rst", "rest"],
    "reStructuredText",
    generated_links = True,
    links = True,
)
