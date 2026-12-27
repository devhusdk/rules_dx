"""C++ gRPC stubs from a proto_library."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core/proto:paths.bzl", "proto_import_paths")
load("//core/proto:protoc.bzl", "run_protoc")

visibility(["//cc"])

_PROTO_TOOLCHAIN = "@protobuf//bazel/private:proto_toolchain_type"

def _cc_grpc_srcs_impl(ctx):
    info = ctx.attr.proto[ProtoInfo]
    stems = [path.removesuffix(".proto") for path in proto_import_paths(info)]
    root = ctx.label.name + "/"
    srcs = [ctx.actions.declare_file(root + stem + ".grpc.pb.cc") for stem in stems]
    hdrs = [ctx.actions.declare_file(root + stem + ".grpc.pb.h") for stem in stems]
    out_dir = "/".join([part for part in [ctx.bin_dir.path, ctx.label.workspace_root, ctx.label.package, ctx.label.name] if part])
    if stems:
        windows = ctx.attr._exec_os[ExecOsInfo].windows
        plugin = ctx.executable.plugin.path
        args = ctx.actions.args()
        args.add("--plugin=protoc-gen-grpc=" + (plugin.replace("/", "\\") if windows else plugin))
        args.add("--grpc_out=" + out_dir)
        run_protoc(
            ctx.actions,
            info,
            args,
            windows = windows,
            executable = ctx.toolchains[_PROTO_TOOLCHAIN].proto.proto_compiler,
            toolchain = None,
            tools = [ctx.attr.plugin[DefaultInfo].files_to_run],
            outputs = srcs + hdrs,
            mnemonic = "CcGrpcProtoc",
            progress_message = "Generating C++ gRPC stubs for %{label}",
        )
    return [
        DefaultInfo(files = depset(srcs)),
        OutputGroupInfo(hdrs = depset(hdrs)),
        CcInfo(compilation_context = cc_common.create_compilation_context(includes = depset([out_dir]))),
    ]

_cc_grpc_srcs = rule(
    implementation = _cc_grpc_srcs_impl,
    doc = "Generates the C++ gRPC stubs of a proto_library below a directory that its CcInfo puts on the include path.",
    attrs = {
        "plugin": attr.label(mandatory = True, executable = True, cfg = "exec", doc = "The protoc plugin of gRPC for C++."),
        "proto": attr.label(mandatory = True, providers = [ProtoInfo], doc = "The proto_library with the service."),
        "_exec_os": attr.label(
            default = "//cli/exec_os",
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
    },
    toolchains = [_PROTO_TOOLCHAIN],
)

def cc_grpc_library(
        *,
        name,
        proto,
        cc_proto,
        grpc = "@grpc//:grpc++_codegen_proto",
        plugin = "@grpc//src/compiler:grpc_cpp_plugin",
        deps = [],
        **kwargs):
    """Compiles the services of proto into C++ gRPC stubs, with the runtime grpc and the protoc plugin of your `grpc` module."""
    common = {
        "tags": ["manual"],
        "testonly": kwargs.get("testonly", False),
        "visibility": ["//visibility:private"],
    }
    srcs = name + "_srcs"
    _cc_grpc_srcs(name = srcs, proto = proto, plugin = plugin, **common)
    native.filegroup(name = name + "_hdrs", srcs = [":" + srcs], output_group = "hdrs", **common)
    cc_library(
        name = name,
        srcs = [":" + srcs],
        hdrs = [":" + name + "_hdrs"],
        deps = [":" + srcs, cc_proto, grpc] + deps,
        **kwargs,
    )
