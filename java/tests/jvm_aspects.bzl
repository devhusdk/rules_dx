"""Test access to the JVM quality aspects."""

load("//java/private/quality:jvm.bzl", _real_bytecode_lint_aspect = "real_bytecode_lint_aspect", _real_jvm_lint_aspect = "real_jvm_lint_aspect")
load("//java/private/quality:jvm_check.bzl", _jvm_check_aspect = "jvm_check_aspect")

visibility(["//android/...", "//core/quality/..."])

real_bytecode_lint_aspect = _real_bytecode_lint_aspect
real_jvm_lint_aspect = _real_jvm_lint_aspect
jvm_check_aspect = _jvm_check_aspect
