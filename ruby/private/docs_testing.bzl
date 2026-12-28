"""Test access to the Ruby docs rule."""

load("//tools/docs/ruby:aspect.bzl", _ruby_library_docs = "ruby_library_docs")

visibility(["//ruby/tests/fixtures/hello"])

ruby_library_docs = _ruby_library_docs
