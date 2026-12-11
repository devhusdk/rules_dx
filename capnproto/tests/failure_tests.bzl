"""Analysis tests for capnp import staging."""

load("//tools/testing/conformance:staging.bzl", "undeclared_input_test")

capnp_undeclared_rust_test = undeclared_input_test("CapnpRust", "capnp", "import")
