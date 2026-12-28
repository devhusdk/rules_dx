"""Test access to the Zig docs rule."""

load("//tools/docs/zig:aspect.bzl", _zig_library_docs = "zig_library_docs")

visibility(["//zig/tests/fixtures/hello"])

zig_library_docs = _zig_library_docs
