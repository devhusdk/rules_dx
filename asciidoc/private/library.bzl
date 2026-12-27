"""The asciidoc_library rule."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

ASCIIDOC = "asciidoc"

asciidoc_library = dx_source_library(
    ASCIIDOC,
    ["adoc", "asciidoc", "asc"],
    "AsciiDoc",
    generated_links = True,
    links = True,
)
