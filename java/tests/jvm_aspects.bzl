"""Test access to the JVM quality aspects."""

load("//java/private/quality:jvm.bzl", _real_spotbugs_lint_aspect = "real_spotbugs_lint_aspect")
load("//java/private/quality:jvm_check.bzl", _jvm_check_aspect = "jvm_check_aspect")

visibility(["//android/...", "//core/quality/..."])

real_spotbugs_lint_aspect = _real_spotbugs_lint_aspect
jvm_check_aspect = _jvm_check_aspect
