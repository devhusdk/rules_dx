"""Tests of the javac --release flag that java_* targets take at language level 17."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

def _options(target):
    options = target[JavaInfo].compilation_info.javac_options
    return " ".join(options if type(options) == "list" else options.to_list())

def _release_impl(env, target):
    asserts.true(env, "--release 17" in _options(target), "level 17 compiles without --release, so it accepts newer APIs")

java_release_test = target_test(
    _release_impl,
    config_settings = {"//command_line_option:java_language_version": "17"},
)

def _no_release_impl(env, target):
    asserts.false(env, "--release" in _options(target), "javac refuses --release for this target")

java_no_release_test = target_test(
    _no_release_impl,
    config_settings = {"//command_line_option:java_language_version": "17"},
)

java_other_level_release_test = target_test(
    _no_release_impl,
    config_settings = {"//command_line_option:java_language_version": "21"},
)
