"""Declares the test toolchains that resolve only in the target configuration a test names them in."""

load("//core:target_toolchain.bzl", "TARGET_TOOLCHAINS")

visibility("private")

def target_toolchain(name, target_settings = [], **kwargs):
    """Declares a toolchain that resolves only where target_toolchains names it; MODULE.bazel registers every one of this package."""
    native.config_setting(
        name = name + "_named",
        flag_values = {TARGET_TOOLCHAINS: str(native.package_relative_label(name))},
        visibility = ["//visibility:private"],
    )
    native.toolchain(
        name = name,
        target_settings = [":" + name + "_named"] + target_settings,
        **kwargs,
    )
