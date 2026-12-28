"""Test access to the Python docs rule."""

load("//tools/docs/python:aspect.bzl", _python_library_docs = "python_library_docs")

visibility(["//python/tests/fixtures/entries"])

python_library_docs = _python_library_docs
