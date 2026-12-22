"""Runs protoc with its C# generator over one proto_library."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core/proto:paths.bzl", "proto_import_paths")
load("//core/proto:protoc.bzl", "run_protoc")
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

def _csharp_proto_srcs_impl(ctx):
    proto_info = ctx.attr.proto[ProtoInfo]
    outs = [ctx.actions.declare_file(ctx.label.name + "/" + pascal_case(path.rsplit("/", 1)[-1][:-len(".proto")]) + ".cs") for path in proto_import_paths(proto_info)]
    args = ctx.actions.args()
    args.add("--csharp_out=" + "/".join([part for part in [ctx.bin_dir.path, ctx.label.repo_root, ctx.label.package, ctx.label.name] if part]))
    run_protoc(
        ctx.actions,
        proto_info,
        args,
        windows = ctx.attr._exec_os[ExecOsInfo].windows,
        executable = ctx.toolchains[_PROTO_TOOLCHAIN].proto.proto_compiler,
        toolchain = None,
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
    """Compiles a proto_library to C# with protoc; deps should hold Google.Protobuf; proto can be in any package."""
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
        **kwargs,
    )
