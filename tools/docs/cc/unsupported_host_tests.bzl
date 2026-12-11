"""Analysis tests that the C, C++ and CUDA docs aspect analyzes and makes no shard on hosts without Doxygen."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load(":aspect.bzl", "real_cc_docs_aspect")

def _impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    groups = dir(target[OutputGroupInfo]) if OutputGroupInfo in target else []
    asserts.false(env, "dx_docs_shards" in groups, "no docs shard without Doxygen, got output groups " + repr(groups))
    return analysistest.end(env)

def _unsupported_exec_test(platform):
    return analysistest.make(
        _impl,
        config_settings = {"//command_line_option:extra_execution_platforms": [str(platform)]},
        extra_target_under_test_aspects = [real_cc_docs_aspect],
    )

_linux_arm64_test = _unsupported_exec_test(Label("//tools/platforms:linux_arm64"))

_windows_arm64_test = _unsupported_exec_test(Label("//tools/platforms:windows_arm64"))

def cc_docs_unsupported_host_tests(name, target, **kwargs):
    """Checks the cc docs aspect on target analyzes without a shard when the exec platform is linux_arm64 or windows_arm64, under --//config:cross_tests only."""
    _linux_arm64_test(name = name + "_linux_arm64", target_compatible_with = cross_tests_compatible_with(), target_under_test = target, **kwargs)
    _windows_arm64_test(name = name + "_windows_arm64", target_compatible_with = cross_tests_compatible_with(), target_under_test = target, **kwargs)
    native.test_suite(name = name, tests = [":" + name + "_linux_arm64", ":" + name + "_windows_arm64"])
