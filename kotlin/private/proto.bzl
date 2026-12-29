"""Kotlin DSL builders generated from Protocol Buffers schemas."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("@rules_kotlin//kotlin:jvm.bzl", _kt_jvm_library = "kt_jvm_library")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core/proto:protoc.bzl", "run_protoc")

visibility(["//kotlin"])

_PROTO_TOOLCHAIN = "@protobuf//bazel/private:proto_toolchain_type"

def _kotlin_proto_sources_impl(ctx):
    srcjar = ctx.actions.declare_file(ctx.label.name + ".srcjar")
    args = ctx.actions.args()
    args.add(srcjar, format = "--kotlin_out=%s")
    run_protoc(
        ctx.actions,
        ctx.attr.proto[ProtoInfo],
        args,
        windows = ctx.attr._exec_os[ExecOsInfo].windows,
        executable = ctx.toolchains[_PROTO_TOOLCHAIN].proto.proto_compiler,
        toolchain = None,
        outputs = [srcjar],
        mnemonic = "KotlinProtoc",
        progress_message = "Generating Kotlin protobuf builders for %{label}",
    )
    return [DefaultInfo(files = depset([srcjar]))]

_kotlin_proto_sources = rule(
    implementation = _kotlin_proto_sources_impl,
    doc = "Generates the Kotlin builders of a proto_library.",
    attrs = {
        "proto": attr.label(mandatory = True, providers = [ProtoInfo], doc = "The proto_library."),
        "_exec_os": attr.label(
            default = "//cli/exec_os",
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
    },
    toolchains = [_PROTO_TOOLCHAIN],
)

def kotlin_proto_library(*, name, proto, java_proto, **kwargs):
    """Compiles the Kotlin builders of proto's own sources. java_proto is the java_proto_library of proto."""
    sources = name + "_srcs"
    _kotlin_proto_sources(name = sources, proto = proto, **dx_pick_kwargs(kwargs, ("tags", "testonly", "target_compatible_with")))
    runtime = [java_proto, Label("@protobuf//java/kotlin:shared_runtime")]
    _kt_jvm_library(name = name, srcs = [":" + sources], deps = runtime, exports = runtime, **kwargs)
