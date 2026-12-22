"""Tests that an image built on Windows holds copies of its blobs, also of those its base already has."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_oci//oci:defs.bzl", "oci_image")
load("@rules_pkg//pkg:tar.bzl", "pkg_tar")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//rust:defs.bzl", "rust_test")

visibility("private")

_WINDOWS = [str(Label("//tools/platforms:windows_x86_64_no_msvc"))]

def _impl(env, target):
    linked = [file.short_path for file in target[DefaultInfo].default_runfiles.files.to_list()]
    asserts.equals(env, [], linked, "{} needs files outside its layout".format(target.label))

_windows_exec_copy_test = platform_target_test(
    _impl,
    config_settings = {
        "//command_line_option:extra_execution_platforms": _WINDOWS,
        "//command_line_option:platforms": _WINDOWS,
    },
)

def windows_exec_copy_tests(name):
    """Declares the images with copied blobs and tests of how they are built and what they hold."""
    layer = name + "_layer"
    base = name + "_base"
    unchanged = name + "_unchanged"
    repeated = name + "_repeated"
    pkg_tar(name = layer, testonly = True, srcs = ["BUILD.bazel"])
    oci_image(name = base, testonly = True, base = "@distroless_static_linux_amd64", tars = [":" + layer])
    oci_image(name = unchanged, testonly = True, base = ":" + base)
    oci_image(name = repeated, testonly = True, base = ":" + base, tars = [":" + layer])
    _windows_exec_copy_test(name = name + "_test", size = "small", target_under_test = ":" + repeated)
    rust_test(
        name = name + "_layers_test",
        size = "small",
        srcs = ["windows_exec_copy_layers_test.rs"],
        data = [":" + base, ":" + repeated, ":" + unchanged],
        env = {
            "BASE_IMAGE": "$(rootpath :{})".format(base),
            "REPEATED_IMAGE": "$(rootpath :{})".format(repeated),
            "UNCHANGED_IMAGE": "$(rootpath :{})".format(unchanged),
        },
        deps = [
            "//tools/testing:dx_testing",
            "@dx_crates//serde_json",
        ],
    )
