"""Java gRPC stubs from a proto_library."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core/proto:protoc.bzl", "run_protoc")

visibility(["//java"])

_JAVA_TOOLCHAIN = "@bazel_tools//tools/jdk:toolchain_type"

_PROTO_TOOLCHAIN = "@protobuf//bazel/private:proto_toolchain_type"

def _java_grpc_library_impl(ctx):
    srcjar = ctx.actions.declare_file(ctx.label.name + "-sources.jar")
    windows = ctx.attr._exec_os[ExecOsInfo].windows
    plugin = ctx.executable._plugin.path
    args = ctx.actions.args()
    args.add("--plugin=protoc-gen-grpc-java=" + (plugin.replace("/", "\\") if windows else plugin))
    args.add(srcjar, format = "--grpc-java_out=%s")
    run_protoc(
        ctx.actions,
        ctx.attr.proto[ProtoInfo],
        args,
        windows = windows,
        executable = ctx.toolchains[_PROTO_TOOLCHAIN].proto.proto_compiler,
        toolchain = None,
        tools = [ctx.attr._plugin[DefaultInfo].files_to_run],
        outputs = [srcjar],
        mnemonic = "JavaGrpcProtoc",
        progress_message = "Generating Java gRPC stubs for %{label}",
    )
    jar = ctx.actions.declare_file("lib{}.jar".format(ctx.label.name))
    deps = java_common.merge([dep[JavaInfo] for dep in [ctx.attr.java_proto] + ctx.attr.grpc])
    java_info = java_common.compile(
        ctx,
        java_toolchain = ctx.toolchains[_JAVA_TOOLCHAIN].java,
        source_jars = [srcjar],
        output = jar,
        deps = [java_common.make_non_strict(deps)],
    )
    runfiles = ctx.runfiles().merge_all([dep[DefaultInfo].default_runfiles for dep in [ctx.attr.java_proto] + ctx.attr.grpc])
    return [java_info, DefaultInfo(files = depset([jar]), runfiles = runfiles)]

_java_grpc_library = rule(
    implementation = _java_grpc_library_impl,
    doc = "Compiles the gRPC services of a proto_library into Java stubs.",
    attrs = {
        "grpc": attr.label_list(mandatory = True, providers = [JavaInfo], doc = "The grpc-java runtime libraries."),
        "java_proto": attr.label(mandatory = True, providers = [JavaInfo], doc = "The java_proto_library of proto."),
        "proto": attr.label(mandatory = True, providers = [ProtoInfo], doc = "The proto_library with the service."),
        "_exec_os": attr.label(
            default = "//cli/exec_os",
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
        "_plugin": attr.label(
            default = "//java/private/grpc:protoc_gen_grpc_java",
            executable = True,
            cfg = "exec",
        ),
    },
    fragments = ["java"],
    provides = [JavaInfo],
    toolchains = [_JAVA_TOOLCHAIN, _PROTO_TOOLCHAIN],
)

def java_grpc_library(
        *,
        name,
        proto,
        java_proto,
        grpc = ["@maven//:io_grpc_grpc_protobuf", "@maven//:io_grpc_grpc_stub"],
        **kwargs):
    """Compiles the services of proto into Java gRPC stubs. grpc lists the grpc-java runtime libraries, by default from your Maven lock."""
    _java_grpc_library(name = name, proto = proto, java_proto = java_proto, grpc = grpc, **kwargs)
