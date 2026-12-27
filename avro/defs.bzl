"""Public Avro API."""

load(
    "//avro/private:codegen.bzl",
    _avro_cc_library = "avro_cc_library",
    _avro_java_library = "avro_java_library",
)
load(
    "//avro/private:defs.bzl",
    _avro_library = "avro_library",
)
load(
    "//avro/private:providers.bzl",
    _AvroInfo = "AvroInfo",
)
load("//tools/docs/avro:defs.bzl", _avro_docs = "avro_docs")

AvroInfo = _AvroInfo
avro_cc_library = _avro_cc_library
avro_java_library = _avro_java_library
avro_library = _avro_library
avro_docs = _avro_docs
