"""The C++ toolchain that rules ask for when they can do without one, and the error of a target that cannot."""

load("@dx_lang_settings//:families.bzl", "FAMILIES")
load("@dx_langs//:cc.bzl", "CC_LANGS")

visibility([
    "//cc/private",
    "//config/tests",
    "//core",
    "//go/private",
    "//tools/testing",
    "//tools/testing/hermetic",
    "@rules_dart//dart/private",
    "@rules_go//go/private",
    "@rules_java//java/bazel/rules",
    "@rules_ruby//ruby/private",
    "@rules_zig//zig/private/...",
])

_CC_TOOLCHAIN_TYPE = Label("@bazel_tools//tools/cpp:toolchain_type")

def needs_cc(families, cc_langs):
    """Returns whether a DX_FAMILIES value holds a language that needs a C or C++ toolchain. True as well when it holds no language."""
    names = [name for name in (families or "").split(",") if name in cc_langs]
    return not names or any([cc_langs[name] for name in names])

_NEEDS_CC = needs_cc(FAMILIES, CC_LANGS)

MISSING_CC_LANGUAGE = "" if _NEEDS_CC else "Bazel uses no C++ toolchain, because .dx/bazelrc names no language that needs one. Run `dx init --apply` after you add the first C or C++ file, or add dx.tools(language = \"cc\") to MODULE.bazel and run `dx init --apply` when no file in the repository is C or C++."

OPTIONAL_CC_TOOLCHAINS = [config_common.toolchain_type(_CC_TOOLCHAIN_TYPE, mandatory = False)] if _NEEDS_CC else []
