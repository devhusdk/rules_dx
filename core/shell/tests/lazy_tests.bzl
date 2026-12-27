"""Tests that shell targets reach the bash for Windows and the coverage tools only when they need them."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core:platform_key.bzl", "on_windows")
load("//core/testing:check_targets.bzl", "declared_check_kinds")
load("//core/testing:reached.bzl", "ReachedLabelsInfo", "reached_labels_aspect")

visibility("private")

_PLATFORM = "//command_line_option:platforms"

_COVERAGE = "//command_line_option:collect_code_coverage"

def _reached_impl(env, target):
    labels = target[ReachedLabelsInfo].labels.to_list()
    asserts.true(env, _reaches(labels, env.ctx.attr.reaches), "does not reach " + env.ctx.attr.reaches)
    asserts.equals(env, env.ctx.attr.bash, any(["dx_msys2" in label.repo_name for label in labels]), "reaches the bash for Windows")
    asserts.equals(env, env.ctx.attr.coverage, _reaches(labels, "coverage_cc_toolchain"), "reaches the C++ toolchain for coverage")

def _reaches(labels, name):
    return any([label.name == name for label in labels])

def _reached_test(coverage = False, settings = {}):
    return platform_target_test(
        _reached_impl,
        attrs = {
            "bash": attr.bool(doc = "Whether the target reaches the pinned bash for Windows."),
            "coverage": attr.bool(default = coverage, doc = "Whether the target reaches the C++ toolchain for coverage."),
            "reaches": attr.string(mandatory = True, doc = "The name of a target or file that the target reaches."),
        },
        config_settings = {_COVERAGE: coverage} | settings,
        extra_target_under_test_aspects = [reached_labels_aspect],
    )

_host_test = _reached_test()

_coverage_test = _reached_test(coverage = True)

_windows_test = _reached_test(settings = {_PLATFORM: [str(Label("//tools/platforms:windows_x86_64_no_msvc"))]})

def lazy_tests(name, scripts):
    """Declares the tests; scripts maps each shell target to its script. Only a test on Windows expects the bash, because the others would download it."""
    tests = []
    for target, script in scripts.items():
        for kind in declared_check_kinds(target):
            tests.append("%s_%s_%s_on_windows" % (name, target, kind))
            _windows_test(name = tests[-1], size = "small", reaches = script, target_under_test = ":%s.%s" % (target, kind))
        tests.append("%s_%s" % (name, target))
        _host_test(name = tests[-1], size = "small", bash = on_windows(True, False), reaches = script, target_under_test = ":" + target)
    for target in [target for target in scripts if target.endswith("_test")]:
        tests.append("%s_%s_coverage" % (name, target))
        _coverage_test(name = tests[-1], size = "small", bash = on_windows(True, False), reaches = scripts[target], target_under_test = ":" + target)
    native.test_suite(name = name, tests = tests)
