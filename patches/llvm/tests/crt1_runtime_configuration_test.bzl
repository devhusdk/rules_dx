"""Tests that glibc crt1.o, built from source, copies the Scrt1.o that the runtime target builds, not a copy in a configuration of its own."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

_ActionInputsInfo = provider(
    doc = "Inputs of the actions of a target.",
    fields = {"paths": "Sorted list of paths."},
)

_Crt1CopyInfo = provider(
    doc = "What crt1.o copies, next to what the runtime target builds.",
    fields = {
        "copied": "Sorted list of the paths crt1.o copies.",
        "runtime": "Sorted list of the paths of the runtime target.",
    },
)

def _action_inputs_impl(target, _ctx):
    return [_ActionInputsInfo(paths = sorted([file.path for action in target.actions for file in action.inputs.to_list()]))]

_action_inputs = aspect(implementation = _action_inputs_impl)

def _crt1_copy_impl(ctx):
    return [_Crt1CopyInfo(
        copied = ctx.attr.crt1[_ActionInputsInfo].paths,
        runtime = sorted([file.path for file in ctx.attr.runtime[DefaultInfo].files.to_list()]),
    )]

crt1_copy = rule(
    implementation = _crt1_copy_impl,
    doc = "Reports what crt1.o copies and what the runtime target builds, both in one configuration.",
    attrs = {
        "crt1": attr.label(doc = "Target that copies crt1.o.", mandatory = True, aspects = [_action_inputs]),
        "runtime": attr.label(doc = "Runtime target whose outputs crt1.o copies.", mandatory = True),
    },
)

def _crt1_runtime_configuration_test_impl(env, target):
    info = target[_Crt1CopyInfo]
    asserts.true(env, info.runtime, "the runtime target has no outputs")
    asserts.equals(env, info.runtime, info.copied)

crt1_runtime_configuration_test = target_test(
    _crt1_runtime_configuration_test_impl,
    config_settings = {str(Label("@llvm//runtimes:prefer_prebuilt")): False},
)
