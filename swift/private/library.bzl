"""The swift_source_library rule."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

swift_source_library = dx_source_library("swift", ["swift"], "Swift")
