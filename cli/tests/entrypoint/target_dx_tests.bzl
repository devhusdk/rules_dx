"""Analysis tests that targets running or bundling dx read the target configuration binary, so dx never compiles a second time as an exec tool."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

_DX = ["cli/cli/dx", "cli/cli/dx.exe", "cli/cli/dx_man", "cli/cli/dx_man.exe"]

def _target_dx_impl(env, target):
    outputs = target[DefaultInfo].files.to_list()
    asserts.true(env, len(outputs) > 0, "%s has no outputs" % target.label)
    root = outputs[0].root.path
    read = [f for action in target.actions for f in action.inputs.to_list() if f.short_path in _DX]
    asserts.true(env, len(read) > 0, "no action of %s reads dx" % target.label)
    for f in read:
        asserts.equals(env, root, f.root.path, "%s reads dx from another configuration than its outputs" % target.label)

target_dx_test = target_test(_target_dx_impl)

def target_dx_tests(name, targets):
    """Fails when an action of a target in targets, keyed by test suffix, reads dx built outside the configuration of its outputs."""
    tests = [name + "_" + suffix for suffix in targets]
    for test, target in zip(tests, targets.values()):
        target_dx_test(name = test, target_under_test = target, size = "small")
    native.test_suite(name = name, tests = tests)
