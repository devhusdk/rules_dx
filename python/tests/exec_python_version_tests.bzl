"""Analysis test that a Python tool built in the exec configuration keeps the rules_dx Python version."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//core/modules:python.bzl", "PYTHON_VERSION")

_PythonVersionInfo = provider(doc = "The Python version flag of a configuration.", fields = ["version"])

def _python_version_probe_impl(ctx):
    return [_PythonVersionInfo(version = ctx.attr._python_version[BuildSettingInfo].value)]

python_version_probe = rule(
    implementation = _python_version_probe_impl,
    doc = "Reports the Python version that picks interpreters and wheels in its configuration.",
    attrs = {"_python_version": attr.label(default = "//config:python_version")},
)

def _exec_tool_impl(ctx):
    return [ctx.attr.tool[_PythonVersionInfo]]

exec_tool = rule(
    implementation = _exec_tool_impl,
    doc = "Builds a probe as an exec tool.",
    attrs = {"tool": attr.label(cfg = "exec", mandatory = True, providers = [_PythonVersionInfo])},
)

def _exec_python_version_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, PYTHON_VERSION, analysistest.target_under_test(env)[_PythonVersionInfo].version)
    return analysistest.end(env)

exec_python_version_test = analysistest.make(
    _exec_python_version_test_impl,
    config_settings = {str(Label("//config:python_version")): PYTHON_VERSION},
)
