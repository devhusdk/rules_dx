"""Analysis test that ts_proto_srcs joins several descriptor sets into one flag."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core:platform_key.bzl", "path_list_separator")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

def _impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, "TsProto")
    asserts.equals(env, 1, len(actions))
    argv = actions[0].argv
    flags = [i for i, arg in enumerate(argv) if arg == "--descriptor_set_in"]
    asserts.equals(env, 1, len(flags), "expected one --descriptor_set_in: %s" % argv)
    joined = argv[flags[0] + 1]
    sep = path_list_separator(ctx.attr._exec_os[ExecOsInfo].windows)
    asserts.true(env, len(joined.split(sep)) >= 2, "descriptor sets not joined by '%s': %s" % (sep, joined))
    return analysistest.end(env)

_test = analysistest.make(
    _impl,
    attrs = {
        "_exec_os": attr.label(
            default = "//cli/exec_os",
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
    },
)

def proto_args_tests(name, target):
    """Declares the descriptor set argv test."""
    _test(name = name, size = "small", target_under_test = target)
