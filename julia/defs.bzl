"""Public Julia API."""

load(
    "//julia/private:defs.bzl",
    _julia_bench = "julia_bench",
    _julia_binary = "julia_binary",
    _julia_library = "julia_library",
    _julia_package_test = "julia_package_test",
    _julia_pkg_resolve = "julia_pkg_resolve",
    _julia_pkg_resolve_test = "julia_pkg_resolve_test",
    _julia_standalone_binary = "julia_standalone_binary",
    _julia_test = "julia_test",
)
load("//tools/docs/julia:defs.bzl", _julia_doc_shard = "julia_doc_shard")

julia_library = _julia_library
julia_binary = _julia_binary
julia_test = _julia_test
julia_standalone_binary = _julia_standalone_binary
julia_bench = _julia_bench
julia_package_test = _julia_package_test
julia_pkg_resolve = _julia_pkg_resolve
julia_pkg_resolve_test = _julia_pkg_resolve_test
julia_doc_shard = _julia_doc_shard
