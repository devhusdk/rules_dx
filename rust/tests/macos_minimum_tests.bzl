"""Analysis test that rustc gets the minimum macOS version of the build for a library too."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_actions_test")
load("//rust:defs.bzl", "rust_library")

visibility("private")

def _library_impl(env, actions):
    compiles = [action for action in actions if action.mnemonic in ["Rustc", "RustcMetadata"]]
    asserts.true(env, compiles, "want a rustc action")
    for action in compiles:
        asserts.equals(env, "13.5", action.env.get("MACOSX_DEPLOYMENT_TARGET"), action.mnemonic)

_library_test = platform_actions_test(
    _library_impl,
    config_settings = {
        "//command_line_option:macos_minimum_os": "13.5",
        "//command_line_option:platforms": str(Label("//tools/platforms:macos_arm64")),
    },
)

def macos_minimum_tests(name, lib_src, size):
    """Checks the environment of the rustc actions of a library built from lib_src."""
    library = name + "_library"
    rust_library(
        name = library,
        testonly = True,
        srcs = [lib_src],
        tags = ["manual"],
    )
    _library_test(
        name = name,
        size = size,
        target_compatible_with = cross_tests_compatible_with(host = "macos_arm64"),
        target_under_test = ":" + library + "_upstream",
    )
