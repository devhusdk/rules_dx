"""Test access to the Java docs rule."""

load("//tools/docs/jvm:aspect.bzl", _jvm_library_docs = "jvm_library_docs")

visibility(["//java/tests/fixtures/hello"])

jvm_library_docs = _jvm_library_docs
