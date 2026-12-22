"""Analysis tests of php_test under coverage."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:defs.bzl", "coverage_subject_settings", "target_test")
load("//php/private:providers.bzl", "PhpTestInfo")

visibility(["//php/tests/fixtures/runfiles"])

_COVERAGE = coverage_subject_settings()

def _runfile_paths(env):
    return [f.short_path for f in analysistest.target_under_test(env)[DefaultInfo].default_runfiles.files.to_list()]

def _core_impl(env, target):
    asserts.true(env, PhpTestInfo in target, "the core php_test returns PhpTestInfo")
    asserts.equals(env, [], [path for path in _runfile_paths(env) if "pcov" in path])

php_core_coverage_test = target_test(_core_impl, config_settings = _COVERAGE, doc = "The core php_test carries no PCOV under coverage.")

def _forward_impl(env, target):
    paths = _runfile_paths(env)
    name = target.label.name
    asserts.true(env, [path for path in paths if path.endswith("/" + name + ".launch")] != [], "the forwarder writes its own descriptor")
    asserts.true(env, [path for path in paths if "pcov" in path] != [], "the forwarder ships PCOV")

php_forward_coverage_test = target_test(_forward_impl, config_settings = _COVERAGE, doc = "The php_test forwarder runs PHPUnit under PCOV under coverage.")
