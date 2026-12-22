"""Analysis tests for forced warnings-as-errors on custom kotlinc options."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_kotlin//kotlin/internal:opts.bzl", "KotlincOptions")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

def _warnings_as_errors_test_impl(env, target):
    opts = target[KotlincOptions]
    asserts.equals(env, "error", opts.warn)
    asserts.true(env, opts.x_no_param_assertions)

warnings_as_errors_test = target_test(_warnings_as_errors_test_impl)

def _flag_off_test_impl(env, target):
    asserts.equals(env, "report", target[KotlincOptions].warn)

flag_off_test = target_test(
    _flag_off_test_impl,
    config_settings = {str(Label("@rules_dx//config:warnings_as_errors")): False},
)

def _default_warnings_as_errors_test_impl(env, target):
    asserts.equals(env, "error", target[KotlincOptions].warn)

default_warnings_as_errors_test = target_test(
    _default_warnings_as_errors_test_impl,
    config_settings = {str(Label("@rules_dx//config:warnings_as_errors")): True},
)
