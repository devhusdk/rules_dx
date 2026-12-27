"""Public Java API."""

load(
    "//java/private:defs.bzl",
    _java_bench = "java_bench",
    _java_binary = "java_binary",
    _java_fuzz_test = "java_fuzz_test",
    _java_library = "java_library",
    _java_test = "java_test",
)
load("//tools/docs/jvm:defs.bzl", _java_docs = "java_docs")

java_library = _java_library
java_binary = _java_binary
java_test = _java_test
java_fuzz_test = _java_fuzz_test
java_bench = _java_bench
java_docs = _java_docs
