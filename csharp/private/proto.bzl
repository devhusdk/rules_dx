"""Runs protoc with its C# generator over one proto_library."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core:platform_key.bzl", "path_list_separator")
load("//core:rlocation.bzl", "file_path")
load(":defs.bzl", "csharp_library")

visibility(["//csharp", "//csharp/tests"])

_PROTO_TOOLCHAIN = "@protobuf//bazel/private:proto_toolchain_type"

def pascal_case(name):
    """Returns the .cs base name protoc's C# generator writes for a proto basename."""
    out = ""
    cap_next = True
    for ch in name.elems():
        if "a" <= ch and ch <= "z":
            out += ch.upper() if cap_next else ch
            cap_next = False
        elif "A" <= ch and ch <= "Z":
            out += ch
            cap_next = False
        elif "0" <= ch and ch <= "9":
            out += ch
            cap_next = True
        else:
            cap_next = True
    if name.endswith("#"):
        out += "_"
    if out and "0" <= out[0] and out[0] <= "9" and name.startswith("_"):
        out = "_" + out
    return out

def _paths(proto_info):
    """Returns the proto path, relative to the import root, of each direct source."""
    root = proto_info.proto_source_root
    paths = []
    for src in proto_info.direct_sources:
        path = src.path
        if root and path.startswith(root + "/"):
            path = path[len(root) + 1:]
        paths.append(path)
    return paths

def _csharp_proto_srcs_impl(ctx):
    proto_info = ctx.attr.proto[ProtoInfo]
    protos = _paths(proto_info)
    outs = [ctx.actions.declare_file(ctx.label.name + "/" + pascal_case(path.rsplit("/", 1)[-1][:-len(".proto")]) + ".cs") for path in protos]
    descriptors = proto_info.transitive_descriptor_sets
    args = ctx.actions.args()
    args.add("--csharp_out=" + "/".join([ctx.bin_dir.path, ctx.label.package, ctx.label.name]).replace("//", "/"))
    args.add_joined("--descriptor_set_in", descriptors, join_with = path_list_separator(ctx.attr._exec_os[ExecOsInfo].windows), format_each = "%s", omit_if_empty = True, map_each = file_path)
    args.add_all(protos)
    ctx.actions.run(
        executable = ctx.toolchains[_PROTO_TOOLCHAIN].proto.proto_compiler,
        toolchain = None,
        arguments = [args],
        inputs = descriptors,
        outputs = outs,
        mnemonic = "CsharpProto",
        progress_message = "Generating C# for %{label}",
    )
    return [DefaultInfo(files = depset(outs))]

csharp_proto_srcs = rule(
    implementation = _csharp_proto_srcs_impl,
    attrs = {
        "proto": attr.label(mandatory = True, providers = [ProtoInfo]),
        "_exec_os": attr.label(
            default = Label("//cli/exec_os"),
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
    },
    toolchains = [config_common.toolchain_type(_PROTO_TOOLCHAIN, mandatory = True)],
    doc = "Generates the <Name>.cs files of one proto_library.",
)

def csharp_proto_library(name, proto, deps = None, visibility = None, **kwargs):
    """Compiles a proto_library to C# with protoc; deps should hold Google.Protobuf."""
    csharp_proto_srcs(
        name = name + "_srcs",
        proto = proto,
        visibility = ["//visibility:private"],
        tags = kwargs.get("tags", None),
        testonly = kwargs.get("testonly", None),
    )
    csharp_library(
        name = name,
        srcs = [":" + name + "_srcs"],
        deps = deps,
        visibility = visibility,
        **kwargs
    )
