"""Analysis test that rules_python's exec tools toolchain resolves to the rules_dx hub, not to a rules_python interpreter repo."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

_EXEC_TOOLS_TOOLCHAIN_TYPE = "@rules_python//python:exec_tools_toolchain_type"

def _resolved_py_exec_tools_toolchain_impl(ctx):
    return [ctx.toolchains[_EXEC_TOOLS_TOOLCHAIN_TYPE]]

resolved_py_exec_tools_toolchain = rule(
    implementation = _resolved_py_exec_tools_toolchain_impl,
    doc = "Returns the ToolchainInfo that toolchain resolution picks for rules_python's exec tools toolchain type.",
    toolchains = [_EXEC_TOOLS_TOOLCHAIN_TYPE],
)

def _exec_tools_toolchain_check(env, target):
    asserts.equals(
        env,
        Label("@dx_python_toolchains//:rules_python_exec_tools"),
        target[platform_common.ToolchainInfo].toolchain_label,
    )

py_exec_tools_toolchain_test = target_test(
    _exec_tools_toolchain_check,
    config_settings = {
        str(Label("//config:toolchains")): True,
        str(Label("@rules_python//python/private:visible_for_testing")): True,
    },
)
