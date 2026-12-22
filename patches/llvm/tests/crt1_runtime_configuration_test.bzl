"""Tests that glibc crt1.o copies the Scrt1.o that the runtime target builds, not a copy in a configuration of its own."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

def _crt1_runtime_configuration_test_impl(ctx):
    env = analysistest.begin(ctx)
    copied = sorted([file.path for action in analysistest.target_actions(env) for file in action.inputs.to_list()])
    runtime = sorted([file.path for file in ctx.attr.runtime[DefaultInfo].files.to_list()])
    asserts.true(env, runtime, "the runtime target has no outputs")
    asserts.equals(env, runtime, copied)
    return analysistest.end(env)

crt1_runtime_configuration_test = analysistest.make(
    _crt1_runtime_configuration_test_impl,
    attrs = {"runtime": attr.label(doc = "Runtime target whose outputs crt1.o copies.", mandatory = True)},
)
