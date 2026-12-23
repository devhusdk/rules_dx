"""Analysis tests that an analysis test reports none of its subject's instrumented files, so coverage never builds a subject that is only analyzed."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core/testing:defs.bzl", "actions_test", "coverage_subject_settings", "target_test")

visibility("private")

_COVERAGE = coverage_subject_settings()

def _subject_impl(ctx):
    return [coverage_common.instrumented_files_info(ctx, source_attributes = ["srcs"])]

_subject = rule(
    implementation = _subject_impl,
    doc = "Reports its srcs as instrumented files.",
    attrs = {"srcs": attr.label_list(allow_files = True, doc = "Instrumented files.")},
)

def _instrumented(env, target):
    asserts.true(env, len(target[InstrumentedFilesInfo].instrumented_files.to_list()) > 0, "the subject reports no instrumented files")

def _ignore_actions(_env, _actions):
    pass

_target_test = target_test(_instrumented, config_settings = _COVERAGE)
_actions_test = actions_test(_ignore_actions, config_settings = _COVERAGE)
_platform_test = platform_target_test(_instrumented, config_settings = _COVERAGE)

def _plain_impl(ctx):
    env = analysistest.begin(ctx)
    _instrumented(env, analysistest.target_under_test(env))
    return analysistest.end(env)

_plain_test = analysistest.make(_plain_impl, config_settings = _COVERAGE)

def _no_subject_files(env, target):
    asserts.true(env, InstrumentedFilesInfo in target, "the analysis test reports no InstrumentedFilesInfo of its own")
    if InstrumentedFilesInfo in target:
        info = target[InstrumentedFilesInfo]
        asserts.equals(env, [], info.instrumented_files.to_list(), "the analysis test forwards its subject's instrumented files")
        asserts.equals(env, [], info.metadata_files.to_list(), "the analysis test forwards its subject's coverage metadata")

_forwards_nothing_test = target_test(_no_subject_files)

def analysistest_coverage_tests(name):
    """Declares a subject with instrumented files, analysis tests of it, and tests that those report none of its files."""
    _subject(name = name + "_subject", srcs = ["analysistest_coverage_tests.bzl"], testonly = True)
    tests = []
    for kind, make in [("target", _target_test), ("actions", _actions_test), ("platform", _platform_test), ("plain", _plain_test)]:
        make(name = name + "_" + kind, size = "small", target_under_test = ":" + name + "_subject")
        _forwards_nothing_test(name = name + "_" + kind + "_forwards_nothing", size = "small", target_under_test = ":" + name + "_" + kind)
        tests += [":" + name + "_" + kind, ":" + name + "_" + kind + "_forwards_nothing"]
    native.test_suite(name = name, tests = tests)
