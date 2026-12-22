"""Analysis tests for thrift include staging."""

load("//tools/testing/conformance:staging.bzl", "undeclared_input_test")

visibility("private")

thrift_undeclared_rust_test = undeclared_input_test("ThriftRust", "thrift")
