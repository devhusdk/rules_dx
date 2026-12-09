"""Analysis tests on the Java toolchain rules_dx registers."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_java//java/common:java_common.bzl", "java_common")

def _multiplex_sandboxing_impl(ctx):
    env = analysistest.begin(ctx)
    toolchain = analysistest.target_under_test(env)[java_common.JavaToolchainInfo]
    asserts.true(env, toolchain._javac_supports_multiplex_workers, "JavaBuilder is not a multiplex worker")
    asserts.true(env, toolchain._javac_supports_worker_multiplex_sandboxing, "JavaBuilder cannot multiplex in a sandbox")
    return analysistest.end(env)

java_multiplex_sandboxing_test = analysistest.make(_multiplex_sandboxing_impl)

def _coverage_sandboxing_impl(ctx):
    env = analysistest.begin(ctx)
    toolchain = analysistest.target_under_test(env)[java_common.JavaToolchainInfo]
    asserts.false(env, toolchain._javac_supports_worker_multiplex_sandboxing, "an instrumented Javac runs in a multiplex sandbox")
    return analysistest.end(env)

java_coverage_sandboxing_test = analysistest.make(
    _coverage_sandboxing_impl,
    config_settings = {"//command_line_option:collect_code_coverage": True},
)
