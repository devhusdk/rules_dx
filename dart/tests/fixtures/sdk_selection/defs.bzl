"""Proof that a build naming an undeclared Dart SDK fails with the declared names."""

load("//core:failure_test.bzl", "failure_test_rule")

visibility("private")

undeclared_sdk_test = failure_test_rule({str(Label("//dart:sdk")): "other"})
