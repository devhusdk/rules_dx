"""Python gRPC stubs from a proto_library."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("@rules_py//py/private:transitions.bzl", "reset_python_flags_transition")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core:platform_key.bzl", "path_list_separator")
load("//core/proto:paths.bzl", "check_proto_package", "proto_import_paths", "proto_out_dir")
load(":defs.bzl", "python_binary", "python_library")

visibility(["//python"])

def _srcs_impl(ctx):
    info = ctx.attr.proto[ProtoInfo]
    check_proto_package(ctx, info)
    outs = [ctx.actions.declare_file(src.basename[:-len(".proto")] + "_pb2_grpc.py", sibling = src) for src in info.direct_sources]
    args = ctx.actions.args()
    args.add_joined(
        info.transitive_descriptor_sets,
        join_with = path_list_separator(ctx.attr._exec_os[ExecOsInfo].windows),
        format_joined = "--descriptor_set_in=%s",
    )
    args.add("--grpc_python_out=" + proto_out_dir(ctx.bin_dir.path, info))
    args.add_all(proto_import_paths(info))
    ctx.actions.run(
        executable = ctx.executable.tool,
        arguments = [args],
        inputs = info.transitive_descriptor_sets,
        outputs = outs,
        mnemonic = "PyGrpcProtoc",
        progress_message = "Generating Python gRPC stubs for %{label}",
    )
    return [DefaultInfo(files = depset(outs))]

_py_grpc_srcs = rule(
    implementation = _srcs_impl,
    cfg = reset_python_flags_transition,
    doc = "Compiles the gRPC services of a proto_library into Python stubs.",
    attrs = {
        "proto": attr.label(mandatory = True, providers = [ProtoInfo], doc = "The proto_library with the service."),
        "tool": attr.label(mandatory = True, executable = True, cfg = "exec", doc = "The protoc binary from grpcio-tools."),
        "_exec_os": attr.label(
            default = "//cli/exec_os",
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
    },
)

_GRPC_TOOLS = Label("@dx_grpc_pypi//grpcio_tools")

def python_grpc_library(name, proto, py_proto, grpc_tools = None, grpc = "@pypi//grpcio", dep_group = None, **kwargs):
    """Compiles the services of proto into <name>_pb2_grpc.py."""
    if grpc_tools == None:
        grpc_tools = _GRPC_TOOLS
        dep_group = "dx-grpc-tools"
    python_binary(
        name = name + "_protoc",
        srcs = ["@rules_dx//python/private:grpc_protoc.py"],
        main = "@rules_dx//python/private:grpc_protoc.py",
        deps = [grpc_tools],
        dep_group = dep_group,
        tags = ["manual"],
        visibility = ["//visibility:private"],
        testonly = kwargs.get("testonly", False),
        x86_64_on_windows_arm64 = True,
    )
    _py_grpc_srcs(
        name = name + "_srcs",
        proto = proto,
        tool = ":" + name + "_protoc",
        tags = ["manual"],
        testonly = kwargs.get("testonly", False),
    )
    python_library(
        name = name,
        srcs = [":" + name + "_srcs"],
        deps = [py_proto, grpc],
        **kwargs
    )
