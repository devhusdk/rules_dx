"""Analysis tests for the SOABI of the rules_dx python_3_12 py_cc toolchains."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/modules:versions.bzl", "PYTHON_VERSION")

visibility("private")

_PY_CC_TOOLCHAIN_TYPE = "@rules_python//python/cc:toolchain_type"

def _soabi_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[platform_common.ToolchainInfo].py_cc_toolchain
    asserts.equals(env, ctx.attr.soabi, info.soabi)
    asserts.equals(env, PYTHON_VERSION, info.python_version)
    asserts.true(env, info.headers != None, "py_cc_toolchain has no headers")
    return analysistest.end(env)

soabi_test = platform_analysistest(
    _soabi_impl,
    attrs = {"soabi": attr.string(mandatory = True)},
)

def _resolved_py_cc_toolchain_impl(ctx):
    return [ctx.toolchains[_PY_CC_TOOLCHAIN_TYPE]]

resolved_py_cc_toolchain = rule(
    implementation = _resolved_py_cc_toolchain_impl,
    doc = "Returns the ToolchainInfo that toolchain resolution picks for the py_cc toolchain type.",
    toolchains = [_PY_CC_TOOLCHAIN_TYPE],
)

def _soabi_resolution_test(platform):
    return platform_analysistest(
        _soabi_impl,
        attrs = {"soabi": attr.string(mandatory = True)},
        config_settings = {
            "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
            str(Label("//config:toolchains")): True,
        },
    )

soabi_macos_arm64_resolution_test = _soabi_resolution_test("macos_arm64")

soabi_macos_x86_64_resolution_test = _soabi_resolution_test("macos_x86_64")

_RESOLUTION_TESTS = {
    "macos_arm64": soabi_macos_arm64_resolution_test,
    "macos_x86_64": soabi_macos_x86_64_resolution_test,
}

def soabi_resolution_tests(name, soabi, target_under_test):
    """Declares one test per macOS platform that the py_cc toolchain resolution picks there has soabi."""
    for platform, test in _RESOLUTION_TESTS.items():
        test(
            name = "{}_{}_test".format(name, platform),
            size = "small",
            soabi = soabi,
            target_compatible_with = platform_constraints(platform),
            target_under_test = target_under_test,
        )
