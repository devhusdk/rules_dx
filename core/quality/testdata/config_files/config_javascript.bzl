"""The rule that owns JavaScript config files of other packages, which a javascript_library cannot take."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

config_javascript_library = dx_source_library("javascript", ["mjs", "js", "cjs"], "JavaScript config")
