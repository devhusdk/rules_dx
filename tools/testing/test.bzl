"""Rust test macros for the tools/testing package."""

load("@dx_crates//:defs.bzl", "aliases")
load("//rust:defs.bzl", "rust_test")

def testing_rust_test(name, srcs = None, deps = [], **kwargs):
    rust_test(
        name = name,
        srcs = srcs or [name + ".rs"],
        aliases = aliases(package_name = "tools/testing"),
        crate_name = name,
        crate_root = name + ".rs",
        deps = deps,
        **kwargs
    )
