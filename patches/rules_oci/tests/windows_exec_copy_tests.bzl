"""Analysis test that an image built on Windows holds copies of its layers and not symlinks to them."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_oci//oci:defs.bzl", "oci_image")
load("@rules_pkg//pkg:tar.bzl", "pkg_tar")
load("//core:platform_analysistest.bzl", "platform_target_test")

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
    """Declares a test on an image with a layer whose base also has one."""
    layer = name + "_layer"
    base = name + "_base"
    image = name + "_image"
    pkg_tar(name = layer, testonly = True, tags = ["manual"], srcs = ["BUILD.bazel"])
    oci_image(name = base, testonly = True, tags = ["manual"], architecture = "amd64", os = "linux", tars = [":" + layer])
    oci_image(name = image, testonly = True, tags = ["manual"], base = ":" + base, tars = [":" + layer])
    _windows_exec_copy_test(name = name + "_test", size = "small", target_under_test = ":" + image)
