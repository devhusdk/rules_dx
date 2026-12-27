"""Public Vue API."""

load("//tools/docs/components:defs.bzl", _vue_docs = "vue_docs")
load(
    "//vue/private:defs.bzl",
    _vue_build = "vue_build",
    _vue_library = "vue_library",
    _vue_test = "vue_test",
)

vue_library = _vue_library
vue_build = _vue_build
vue_test = _vue_test
vue_docs = _vue_docs
