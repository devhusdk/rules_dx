"""Test access to the Kotlin docs rule."""

load("//tools/docs/kotlin:aspect.bzl", _kotlin_library_docs = "kotlin_library_docs")

visibility(["//kotlin/tests/fixtures/hello"])

kotlin_library_docs = _kotlin_library_docs
