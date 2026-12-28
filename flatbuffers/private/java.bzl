"""FlatBuffers Java libraries generated from its schemas."""

load("//core/codegen:schema_java.bzl", "schema_java_aspect", "schema_java_library")
load(":codegen.bzl", "FLATC_ATTRS", "run_flatc")
load(":providers.bzl", "FlatBuffersInfo")

visibility(["//flatbuffers", "//flatbuffers/tests"])

_JAVA_RUNTIME = Label("//flatbuffers:runtime_java")

def _generate_java(ctx, target, schemas, path):
    tree = ctx.actions.declare_directory(path)
    run_flatc(ctx, schemas, ["--java"], schemas.direct_imports, [tree], "FlatcJava", "flatc --java " + str(target.label))
    return [tree]

flatbuffers_java_aspect = schema_java_aspect(
    info = FlatBuffersInfo,
    generate = _generate_java,
    attrs = FLATC_ATTRS,
    runtime = _JAVA_RUNTIME,
    subdir = "_fbs_java",
    mnemonic = "FlatcJava",
)

flatbuffers_java_library = schema_java_library(
    kind = "flatbuffers",
    info = FlatBuffersInfo,
    java_aspect = flatbuffers_java_aspect,
    runtime = _JAVA_RUNTIME,
    doc = "Java classes and runtime for flatbuffers_library schemas. Each library is generated and compiled once, by its own aspect.",
)
