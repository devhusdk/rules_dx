"""The rule that owns the shipped JavaScript configs, which a javascript_library in another package cannot take."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

shipped_javascript_library = dx_source_library("javascript", ["mjs"], "shipped JavaScript config")
