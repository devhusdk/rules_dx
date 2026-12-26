"""Public Zig API."""

load("//tools/docs/zig:defs.bzl", _zig_docs = "zig_docs")
load(
    "//zig/private:defs.bzl",
    _zig_bench = "zig_bench",
    _zig_binary = "zig_binary",
    _zig_library = "zig_library",
    _zig_test = "zig_test",
)

zig_library = _zig_library
zig_binary = _zig_binary
zig_test = _zig_test
zig_bench = _zig_bench
zig_docs = _zig_docs
