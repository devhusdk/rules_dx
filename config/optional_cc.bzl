"""The C++ toolchain that rules ask for when they can do without one."""

load("@dx_lang_settings//:cc.bzl", "NEEDS_CC")

visibility([
    "//go/private",
    "@rules_dart//dart/private",
    "@rules_go//go/private",
    "@rules_java//java/bazel/rules",
    "@rules_zig//zig/private/...",
])

_CC_TOOLCHAIN_TYPE = Label("@bazel_tools//tools/cpp:toolchain_type")

OPTIONAL_CC_TOOLCHAINS = [config_common.toolchain_type(_CC_TOOLCHAIN_TYPE, mandatory = False)] if NEEDS_CC else []
