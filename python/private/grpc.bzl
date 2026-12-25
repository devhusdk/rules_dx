"""Python gRPC stubs from a proto_library."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("@rules_py//py/private:transitions.bzl", "reset_python_flags_transition")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core/proto:paths.bzl", "proto_out_dir")
load("//core/proto:protoc.bzl", "declare_beside_protos", "run_protoc")
load(":defs.bzl", "python_library")

visibility(["//python", "//python/tests"])

PyGrpcStubsInfo = provider(
    doc = "The gRPC stubs of one proto_library.",
    fields = {"files": "Depset of the _pb2_grpc.py files."},
)

def _py_grpc_aspect_impl(target, ctx):
    info = target[ProtoInfo]
    outs = declare_beside_protos(ctx.actions, info, "_pb2_grpc.py")
    if outs:
        args = ctx.actions.args()
        args.add("--grpc_python_out=" + proto_out_dir(ctx.bin_dir.path, info))
        run_protoc(
            ctx.actions,
            info,
            args,
            windows = ctx.attr._exec_os[ExecOsInfo].windows,
            executable = ctx.executable._protoc,
            outputs = outs,
            mnemonic = "PyGrpcProtoc",
            progress_message = "Generating Python gRPC stubs for %{label}",
        )
    return [PyGrpcStubsInfo(files = depset(outs))]

py_grpc_aspect = aspect(
    implementation = _py_grpc_aspect_impl,
    doc = "Compiles the gRPC services of a proto_library into Python stubs beside its sources, once for every target that uses them.",
    required_providers = [ProtoInfo],
    provides = [PyGrpcStubsInfo],
    attrs = {
        "_exec_os": attr.label(
            default = "//cli/exec_os",
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
        "_protoc": attr.label(
            default = "//config:python_grpc_protoc",
            executable = True,
            cfg = "exec",
        ),
    },
)

def _srcs_impl(ctx):
    return [DefaultInfo(files = ctx.attr.proto[PyGrpcStubsInfo].files)]

_py_grpc_srcs = rule(
    implementation = _srcs_impl,
    cfg = reset_python_flags_transition,
    doc = "Returns the Python gRPC stubs of a proto_library.",
    attrs = {
        "proto": attr.label(mandatory = True, providers = [ProtoInfo], aspects = [py_grpc_aspect], doc = "The proto_library with the service."),
    },
)

def python_grpc_library(name, proto, py_proto, grpc = "@pypi//grpcio", **kwargs):
    """Compiles the services of proto into Python gRPC stubs. proto can be in any package; each stub keeps the import path of its .proto file."""
    _py_grpc_srcs(
        name = name + "_srcs",
        proto = proto,
        tags = ["manual"],
        testonly = kwargs.get("testonly", False),
        visibility = ["//visibility:private"],
    )
    python_library(
        name = name,
        srcs = [":" + name + "_srcs"],
        deps = [py_proto, grpc],
        **kwargs,
    )
