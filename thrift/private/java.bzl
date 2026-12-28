"""Thrift Java libraries generated from its schemas."""

load("//core/codegen:schema_java.bzl", "schema_java_aspect", "schema_java_library")
load(":codegen.bzl", "THRIFT_COMPILER_ATTRS", "generate_trees")
load(":providers.bzl", "ThriftInfo")

visibility(["//thrift", "//thrift/tests"])

_JAVA_RUNTIME = Label("@dx_thrift//:java_runtime")

def _generate_java(ctx, _target, schemas, path):
    return generate_trees(ctx, schemas, "java:generated_annotations=suppress", path, "ThriftJava")

thrift_java_aspect = schema_java_aspect(
    info = ThriftInfo,
    generate = _generate_java,
    attrs = THRIFT_COMPILER_ATTRS,
    runtime = _JAVA_RUNTIME,
    subdir = "_thrift_java",
    mnemonic = "ThriftJava",
)

thrift_java_library = schema_java_library(
    kind = "thrift",
    info = ThriftInfo,
    java_aspect = thrift_java_aspect,
    runtime = _JAVA_RUNTIME,
    doc = "Java classes and runtime for thrift_library schemas. Each library is generated and compiled once, by its own aspect.",
)
