"""Test access to the Scala docs rule."""

load("//tools/docs/scala:aspect.bzl", _scala_library_docs = "scala_library_docs")

visibility(["//scala/tests/fixtures/hello"])

scala_library_docs = _scala_library_docs
