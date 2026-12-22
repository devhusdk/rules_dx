"""Analysis test that a tool built for the execution platform under the CUDA host transition is the same build as the tool built from the configuration above it."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load("//cuda/private/toolchain:transition.bzl", "cuda_host_transition")

visibility("private")

_ToolInfo = provider(doc = "Output of the exec tool a target depends on.", fields = ["file"])

def _tool_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, "")
    return [DefaultInfo(files = depset([out]))]

_tool = rule(implementation = _tool_impl)

def _exec_user_impl(ctx):
    return [_ToolInfo(file = ctx.file.tool)]

_exec_user = rule(
    implementation = _exec_user_impl,
    attrs = {
        "host_compiler": attr.string(),
        "tool": attr.label(cfg = "exec", allow_single_file = True),
    },
)

_SharedToolInfo = provider(doc = "Exec tool outputs seen from the plain and the CUDA host configuration.", fields = ["plain", "cuda_host"])

def _probe_impl(ctx):
    return [_SharedToolInfo(
        plain = ctx.attr.plain[_ToolInfo].file,
        cuda_host = ctx.attr.cuda_host[0][_ToolInfo].file,
    )]

_probe = rule(
    implementation = _probe_impl,
    attrs = {
        "cuda_host": attr.label(cfg = cuda_host_transition),
        "host_compiler": attr.string(),
        "plain": attr.label(),
    },
)

def _shared_impl(env, target):
    info = target[_SharedToolInfo]
    asserts.equals(env, info.plain.path, info.cuda_host.path, "the CUDA host transition forks the exec configuration of its tools")

_shared_test = target_test(_shared_impl)

def cuda_exec_config_tests(name):
    """Declares a tool reached through the CUDA host transition and from the plain configuration, and checks both share one exec build."""
    _tool(name = name + "_tool", tags = ["manual"])
    _exec_user(name = name + "_user", tool = ":" + name + "_tool", tags = ["manual"])
    _probe(name = name + "_probe", plain = ":" + name + "_user", cuda_host = ":" + name + "_user", tags = ["manual"])
    _shared_test(name = name, target_under_test = ":" + name + "_probe", size = "small")
