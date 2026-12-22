"""The custom GCC 16 toolchain, both as a consumer registers it and as tests name it for their target configuration only."""

load("//core:platform_key.bzl", "platform_constraints")

visibility(["//core/tests/target_toolchains"])

def custom_gcc_x86_64_toolchain(name, declare = native.toolchain):
    """Declares the custom GCC 16 toolchain for linux_x86_64 with declare, a toolchain macro."""
    declare(
        name = name,
        exec_compatible_with = platform_constraints("linux_x86_64"),
        target_compatible_with = platform_constraints("linux_x86_64"),
        target_settings = [Label("//cc/private/toolchain:gcc_selected")],
        toolchain = Label("@custom_gcc_x86_64//:_cc_toolchain"),
        toolchain_type = Label("@bazel_tools//tools/cpp:toolchain_type"),
    )
