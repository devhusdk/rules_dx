"""Cap'n Proto Java libraries generated from its schemas."""

load("//core/codegen:schema_java.bzl", "schema_java_aspect", "schema_java_library")
load(":codegen.bzl", "CAPNP_ATTRS", "run_capnp")
load(":providers.bzl", "CapnprotoInfo")

visibility(["//capnproto", "//capnproto/tests"])

_JAVA_RUNTIME = Label("//capnproto:runtime_java")

def _generate_java(ctx, _target, schemas, path):
    tree = ctx.actions.declare_directory(path)
    run_capnp(ctx, schemas, ctx.executable._capnpc_java, struct(path = "", staged = tree), [tree], "CapnpJava")
    return [tree]

capnproto_java_aspect = schema_java_aspect(
    info = CapnprotoInfo,
    generate = _generate_java,
    attrs = CAPNP_ATTRS | {
        "_capnpc_java": attr.label(default = Label("@dx_capnproto_java//:capnpc-java"), executable = True, cfg = "exec"),
    },
    runtime = _JAVA_RUNTIME,
    subdir = "_capnp_java",
    mnemonic = "CapnpJava",
)

capnproto_java_library = schema_java_library(
    kind = "capnp",
    info = CapnprotoInfo,
    java_aspect = capnproto_java_aspect,
    runtime = _JAVA_RUNTIME,
    doc = "Java classes and runtime for capnproto_library schemas. Each library is generated and compiled once, by its own aspect. Every schema needs the $Java.package annotation from /capnp/java.capnp.",
)
