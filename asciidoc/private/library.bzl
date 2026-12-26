"""The asciidoc_library rule."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

asciidoc_library = dx_source_library(
    "asciidoc",
    ["adoc", "asciidoc", "asc"],
    "AsciiDoc",
)
