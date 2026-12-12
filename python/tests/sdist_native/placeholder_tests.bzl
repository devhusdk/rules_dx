"""Unit tests that native sdist toolchain flags keep Bazel placeholders."""

load("@rules_py//uv/private/pep517_whl:cc_layer.bzl", "cc_layer_test_util")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")

_MARKER = cc_layer_test_util.execroot_marker
_SDKROOT = "__BAZEL_XCODE_SDKROOT__"

def _checks():
    absolutize = cc_layer_test_util.absolutize_flag
    return [
        expect_equal("a bare placeholder path stays", absolutize(_SDKROOT + "/usr/lib"), _SDKROOT + "/usr/lib"),
        expect_equal("a prefixed placeholder path stays", absolutize("-I" + _SDKROOT + "/usr/include"), "-I" + _SDKROOT + "/usr/include"),
        expect_equal("an -isysroot placeholder stays", absolutize("-isysroot" + _SDKROOT + "/sdk"), "-isysroot" + _SDKROOT + "/sdk"),
        expect_equal("a bare relative path gets the marker", absolutize("external/sdk/usr/lib"), _MARKER + "/external/sdk/usr/lib"),
        expect_equal("a prefixed relative path gets the marker", absolutize("-Iexternal/sdk/include"), "-I" + _MARKER + "/external/sdk/include"),
    ]

def placeholder_tests(name):
    """Declares the cc_layer placeholder flag test."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _checks(),
    )
