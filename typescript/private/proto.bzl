"""Runs protoc with protoc-gen-es over one proto_library."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core:platform_key.bzl", "path_list_separator")
load("//core:rlocation.bzl", "file_path")
load(":defs.bzl", "typescript_library")

_PROTO_TOOLCHAIN = "@protobuf//bazel/private:proto_toolchain_type"

visibility(["//..."])

def _es_files(proto_info):
    """Returns the proto path, relative to the import root, of each direct source."""
    root = proto_info.proto_source_root
    paths = []
    for src in proto_info.direct_sources:
        path = src.path
        if root and path.startswith(root + "/"):
            path = path[len(root) + 1:]
        paths.append(path)
    return paths

def _out_dir(ctx, info):
    """Returns the protoc output directory that matches the sibling-declared files."""
    root = info.proto_source_root
    bin_dir = ctx.bin_dir.path
    if root.startswith(bin_dir):
        root = root[len(bin_dir):].removeprefix("/")
    if root in ("", "."):
        return bin_dir
    return bin_dir + "/" + root

def _check_package(ctx, info):
    for src in info.direct_sources:
        if src.owner.repo_name != ctx.label.repo_name or src.owner.package != ctx.label.package:
            fail("%s must be in the package of its proto_library %s" % (ctx.label, ctx.attr.proto.label))

def _ts_proto_srcs_impl(ctx):
    proto_info = ctx.attr.proto[ProtoInfo]
    _check_package(ctx, proto_info)
    protos = _es_files(proto_info)
    outs = [ctx.actions.declare_file(src.basename[:-len(".proto")] + "_pb.ts", sibling = src) for src in proto_info.direct_sources]
    plugin = ctx.executable._plugin
    descriptors = proto_info.transitive_descriptor_sets
    windows = ctx.attr._exec_os[ExecOsInfo].windows
    plugin_path = plugin.path
    if windows:
        plugin_path = plugin_path.replace("/", "\\")
    args = ctx.actions.args()
    args.add("--plugin=protoc-gen-es=" + plugin_path)
    args.add("--es_out=target=ts:" + _out_dir(ctx, proto_info))
    args.add_joined("--descriptor_set_in", descriptors, join_with = path_list_separator(windows), format_each = "%s", omit_if_empty = True, map_each = file_path)
    args.add_all(protos)
    ctx.actions.run(
        executable = ctx.toolchains[_PROTO_TOOLCHAIN].proto.proto_compiler,
        toolchain = None,
        arguments = [args],
        inputs = descriptors,
        tools = [ctx.attr._plugin[DefaultInfo].files_to_run],
        env = {"BAZEL_BINDIR": "."},
        outputs = outs,
        mnemonic = "TsProto",
        progress_message = "Generating TypeScript for %{label}",
    )
    return [DefaultInfo(files = depset(outs))]

ts_proto_srcs = rule(
    implementation = _ts_proto_srcs_impl,
    attrs = {
        "proto": attr.label(doc = "Proto library to generate from.", mandatory = True, providers = [ProtoInfo]),
        "_exec_os": attr.label(
            default = "//cli/exec_os",
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
        "_plugin": attr.label(
            default = "//javascript/private/quality/bin:protoc_gen_es_tool",
            executable = True,
            cfg = "exec",
        ),
    },
    toolchains = [config_common.toolchain_type(_PROTO_TOOLCHAIN, mandatory = True)],
    doc = "Generates the <name>_pb.ts modules of one proto_library.",
)

def typescript_proto_library(name, proto, deps = None, visibility = None, **kwargs):
    """Compiles a proto_library to TypeScript with protoc-gen-es; deps should hold @bufbuild/protobuf; proto must sit in the proto_library's package."""
    ts_proto_srcs(
        name = name + "_srcs",
        proto = proto,
        visibility = ["//visibility:private"],
        tags = kwargs.get("tags", None),
        testonly = kwargs.get("testonly", None),
    )
    if kwargs.get("tsconfig", None) != None and kwargs.get("isolated_typecheck", None) == None:
        kwargs["isolated_typecheck"] = False
    typescript_library(
        name = name,
        srcs = [":" + name + "_srcs"],
        deps = deps,
        visibility = visibility,
        **kwargs
    )
