"""Public Dart API."""

load(
    "//dart/private:defs.bzl",
    _dart_bench = "dart_bench",
    _dart_binary = "dart_binary",
    _dart_codegen = "dart_codegen",
    _dart_config = "dart_config",
    _dart_library = "dart_library",
    _dart_package_metadata = "dart_package_metadata",
    _dart_test = "dart_test",
)
load("//tools/docs/dart:defs.bzl", _dart_doc_shard = "dart_doc_shard")

dart_bench = _dart_bench
dart_binary = _dart_binary
dart_codegen = _dart_codegen
dart_config = _dart_config
dart_library = _dart_library
dart_package_metadata = _dart_package_metadata
dart_test = _dart_test
dart_doc_shard = _dart_doc_shard
