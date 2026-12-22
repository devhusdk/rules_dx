"""Analysis tests that native_test runs its src directly and expands location variables in env over data."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:native_test.bzl", "native_test")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

def _env_impl(env, target):
    asserts.equals(env, "_main/core/tests/answer_fixture.txt", target[RunEnvironmentInfo].environment["DX_FIXTURE"])

_env_test = target_test(_env_impl)

def _linked_inputs(env):
    exe = analysistest.target_under_test(env)[DefaultInfo].files_to_run.executable
    return [f.path for action in analysistest.target_actions(env) if exe in action.outputs.to_list() for f in action.inputs.to_list()]

def _target_src_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, [ctx.executable.src.path], _linked_inputs(env))
    asserts.false(env, ctx.attr.upstream_declared, "native_test declared a _upstream target")
    return analysistest.end(env)

_target_src_test = analysistest.make(_target_src_impl, attrs = {
    "src": attr.label(executable = True, cfg = "target"),
    "upstream_declared": attr.bool(),
})

def _file_src_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, [ctx.file.src.path], _linked_inputs(env))
    return analysistest.end(env)

_file_src_test = analysistest.make(_file_src_impl, attrs = {"src": attr.label(allow_single_file = True)})

def native_test_tests(name):
    """Declares native_tests over an executable target and a file, and the tests that read their providers and actions."""
    native_test(
        name = name + "_subject",
        src = "//core/tests:wrapper_forward_exit_zero",
        data = ["answer_fixture.txt"],
        env = {"DX_FIXTURE": "$(rlocationpath answer_fixture.txt)"},
        tags = ["manual", "no-coverage"],
        testonly = True,
    )
    native_test(
        name = name + "_file_subject",
        src = "native_test_fixture.sh",
        tags = ["manual", "no-coverage"],
        testonly = True,
    )
    _env_test(name = name, size = "small", target_under_test = ":" + name + "_subject")
    _target_src_test(
        name = name + "_target_src",
        size = "small",
        target_under_test = ":" + name + "_subject",
        src = "//core/tests:wrapper_forward_exit_zero",
        upstream_declared = native.existing_rule(name + "_subject_upstream") != None,
    )
    _file_src_test(
        name = name + "_file_src",
        size = "small",
        target_under_test = ":" + name + "_file_subject",
        src = "native_test_fixture.sh",
    )
