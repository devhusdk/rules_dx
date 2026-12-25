"""Analysis test that a Python tool built in the exec configuration keeps the rules_dx Python version."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//core/modules:versions.bzl", "PYTHON_VERSION")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

_PythonVersionInfo = provider(doc = "The Python version flag of a configuration.", fields = ["version"])

def _python_version_probe_impl(ctx):
    return [_PythonVersionInfo(version = ctx.attr._python_version[BuildSettingInfo].value)]

python_version_probe = rule(
    implementation = _python_version_probe_impl,
    doc = "Reports the Python version that picks interpreters and wheels in its configuration.",
    attrs = {"_python_version": attr.label(default = "@rules_py//py/private/interpreter:python_version")},
)

def _exec_tool_impl(ctx):
    return [ctx.attr.tool[_PythonVersionInfo]]

exec_tool = rule(
    implementation = _exec_tool_impl,
    doc = "Builds a probe as an exec tool.",
    attrs = {"tool": attr.label(cfg = "exec", mandatory = True, providers = [_PythonVersionInfo])},
)

def _exec_python_version_test_impl(env, target):
    asserts.equals(env, PYTHON_VERSION, target[_PythonVersionInfo].version)

exec_python_version_test = target_test(
    _exec_python_version_test_impl,
    config_settings = {str(Label("@rules_py//py/private/interpreter:python_version")): PYTHON_VERSION},
)
