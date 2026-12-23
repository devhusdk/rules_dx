"""Analysis test that the starlark_test harness link is a plain symlink."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:defs.bzl", "expect_equal", "starlark_binary", "target_test")

visibility("private")

def _impl(env, target):
    executable = target[DefaultInfo].files_to_run.executable
    links = [a for a in analysistest.target_actions(env) if executable in a.outputs.to_list()]
    asserts.equals(env, 1, len(links))
    asserts.equals(env, "Symlink", links[0].mnemonic)

_harness_link_test = target_test(_impl)

def harness_link_tests(name):
    """Instantiates the harness link analysis test."""
    starlark_binary(
        name = name + "_subject",
        mode = "unit",
        checks = [expect_equal("trivial", 1, 1)],
    )
    _harness_link_test(name = name + "_test", size = "small", target_under_test = ":" + name + "_subject")
    native.test_suite(name = name, tests = [":" + name + "_test"])
