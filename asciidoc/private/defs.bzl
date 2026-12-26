"""AsciiDoc source ownership for dx quality."""

load("//core:wrapper.bzl", "dx_source_library")

visibility(["//asciidoc"])

asciidoc_library = dx_source_library(
    "asciidoc",
    ["adoc", "asciidoc", "asc"],
    "AsciiDoc",
)
