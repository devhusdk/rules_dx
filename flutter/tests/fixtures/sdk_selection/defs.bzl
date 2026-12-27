"""Proof that a build naming an undeclared Flutter SDK fails with the declared names."""

load("//core:failure_test.bzl", "failure_test_rule")

visibility("private")

undeclared_sdk_test = failure_test_rule({str(Label("//flutter:sdk")): "other"})
