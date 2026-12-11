"""Test access to the Scala quality aspects."""

load("//scala/private/quality:scala.bzl", _real_scala_lint_aspect = "real_scala_lint_aspect")

visibility(["//core/quality/..."])

real_scala_lint_aspect = _real_scala_lint_aspect
