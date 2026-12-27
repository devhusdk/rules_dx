"""Proof that a build naming an undeclared Rust toolchain fails with the declared names."""

load("//core:failure_test.bzl", "failure_test_rule")

visibility("private")

undeclared_toolchain_test = failure_test_rule({str(Label("//rust:toolchain")): "other"})
