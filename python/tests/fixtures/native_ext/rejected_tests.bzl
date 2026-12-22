"""Analysis tests that a C++ extension rejects a //cc:compiler without a toolchain for its target platform."""

load("//cc/private/toolchain:unavailable.bzl", "GCC_UNSUPPORTED")
load("//cc/private/toolchain/msvc:unavailable.bzl", "UNSUPPORTED")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:failure_test.bzl", "failure_test_rule")

visibility("private")

_CASES = {
    "gcc": ("windows_x86_64", GCC_UNSUPPORTED),
    "msvc": ("linux_x86_64", UNSUPPORTED),
}

def _make(compiler):
    platform, _ = _CASES[compiler]
    return failure_test_rule({
        "//command_line_option:platforms": [str(Label("//tools/platforms:" + platform))],
        str(Label("//cc:compiler")): compiler,
    })

_gcc_test = _make("gcc")
_msvc_test = _make("msvc")

_RULES = {
    "gcc": _gcc_test,
    "msvc": _msvc_test,
}

def rejected_compiler_tests(name, target_under_test):
    """Checks that target_under_test fails analysis with the reason the compiler is unavailable."""
    tests = []
    for compiler, (platform, message) in _CASES.items():
        test = "{}_{}_{}".format(name, compiler, platform)
        _RULES[compiler](
            name = test,
            size = "small",
            expected_failure_substring = message,
            target_compatible_with = cross_tests_compatible_with(platform),
            target_under_test = target_under_test,
        )
        tests.append(":" + test)
    native.test_suite(name = name, tests = tests)
