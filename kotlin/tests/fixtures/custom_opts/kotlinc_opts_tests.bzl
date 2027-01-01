"""Analysis tests for the kotlinc options a target compiles with."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_kotlin//kotlin/internal:opts.bzl", "KotlincOptions")
load("//core/testing:defs.bzl", "target_test")
load("//kotlin:defs.bzl", "kotlin_library", "kotlinc_options")

visibility("private")

_MARKER = "customopts.Added"

_WARN_CASES = {
    "default": ({}, "error"),
    "other_package": ({"kotlinc_opts": "//kotlin/private:base_opts"}, "error"),
    "own_report": ({"kotlinc_opts": ":custom"}, "report"),
    "own_report_opt_in": ({"kotlinc_opts": ":custom", "opt_in": [_MARKER]}, "report"),
    "unset": ({"kotlinc_opts": ":own_opt_in"}, "error"),
    "unset_base": ({"kotlinc_opts": ":based_on_unset"}, "error"),
    "unset_opt_in": ({"kotlinc_opts": ":own_opt_in", "opt_in": [_MARKER]}, "error"),
    "unset_over_report": ({"kotlinc_opts": ":based_on_custom"}, "report"),
}

def _warn_test_impl(env, target):
    asserts.equals(env, env.ctx.attr.warn, target[KotlincOptions].warn)

_warn_test = target_test(_warn_test_impl, attrs = {"warn": attr.string(mandatory = True, doc = "The warn option of the target.")})

def warn_tests(name):
    """Checks for each of _WARN_CASES, a dict from target name to (attrs of a kotlin_library, warn), that the library compiles with that warn option."""
    kotlinc_options(name = "based_on_custom", base = ":custom", x_consistent_data_class_copy_visibility = True)
    kotlinc_options(name = "based_on_unset", base = ":own_opt_in", x_consistent_data_class_copy_visibility = True)
    for case, (attrs, warn) in _WARN_CASES.items():
        kotlin_library(name = case, testonly = True, srcs = ["customopts/Lib.kt"], tags = ["manual"], **attrs)
        _warn_test(
            name = "%s_%s_test" % (name, case),
            size = "small",
            target_under_test = ":%s_kotlinc_opts" % case if attrs else "//kotlin/private:strict_opts",
            warn = warn,
        )
    native.test_suite(
        name = name,
        tests = ["%s_%s_test" % (name, case) for case in _WARN_CASES],
    )

def _opts_test_impl(env, target):
    opts = target[KotlincOptions]
    asserts.true(env, opts.x_no_param_assertions)
    asserts.equals(env, "2.3", opts.language_version)

opts_test = target_test(_opts_test_impl)

def _opt_in_test_impl(env, target):
    asserts.equals(env, ["customopts.Declared", _MARKER], target[KotlincOptions].x_optin)

opt_in_test = target_test(_opt_in_test_impl)
