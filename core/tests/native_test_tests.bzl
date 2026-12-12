"""Analysis test that native_test expands location variables in env over data."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:native_test.bzl", "native_test")
load("//core/private/testing:defs.bzl", "target_test")

def _env_impl(env, target):
    asserts.equals(env, "rules_dx/core/tests/answer_fixture.txt", target[RunEnvironmentInfo].environment["DX_FIXTURE"])

_env_test = target_test(_env_impl)

def native_test_tests(name):
    """Declares a native_test with an rlocationpath env entry and the test that reads its RunEnvironmentInfo."""
    native_test(
        name = name + "_subject",
        src = "//core/quality:real_result_check",
        data = ["answer_fixture.txt"],
        env = {"DX_FIXTURE": "$(rlocationpath answer_fixture.txt)"},
        tags = ["manual", "no-coverage"],
        testonly = True,
    )
    _env_test(name = name, size = "small", target_under_test = ":" + name + "_subject")
