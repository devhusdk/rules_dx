"""Public Java API."""

load("@rules_java//java:defs.bzl", _java_plugin = "java_plugin")
load("//java/private:defs.bzl", _java_bench = "java_bench", _java_binary = "java_binary", _java_fuzz_test = "java_fuzz_test", _java_library = "java_library", _java_test = "java_test")

java_library = _java_library
java_plugin = _java_plugin
java_binary = _java_binary
java_test = _java_test
java_fuzz_test = _java_fuzz_test
java_bench = _java_bench
