"""The C++ toolchain that rules ask for when they can do without one, and the error of a target that cannot."""

load("@dx_lang_settings//:cc.bzl", "NEEDS_CC")

visibility([
    "//cc/private",
    "//core",
    "//go/private",
    "@rules_dart//dart/private",
    "@rules_go//go/private",
    "@rules_java//java/bazel/rules",
    "@rules_ruby//ruby/private",
    "@rules_zig//zig/private/...",
])

_CC_TOOLCHAIN_TYPE = Label("@bazel_tools//tools/cpp:toolchain_type")

MISSING_CC_LANGUAGE = "" if NEEDS_CC else "Bazel uses no C++ toolchain, because .dx/bazelrc names no language that needs one. Run `dx init --apply` after you add the first C or C++ file, or add dx.tools(language = \"cc\") to MODULE.bazel and run `dx init --apply` when no file in the repository is C or C++."

OPTIONAL_CC_TOOLCHAINS = [config_common.toolchain_type(_CC_TOOLCHAIN_TYPE, mandatory = False)] if NEEDS_CC else []
