"""Analysis tests that the selected compiler decides the toolchain env of a native sdist build."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_py//py/private:transitions.bzl", "python_transition")
load("//core:platform_key.bzl", "platform_constraints")
load("//tools/testing:analysis_actions.bzl", "single_action")

visibility("private")

_COMPILER = str(Label("//cc:compiler"))
_DEP_GROUP = str(Label("@rules_py//uv/private/constraints/dep_group:dep_group"))
_BASELINE = str(Label("@rules_py//uv/private/constraints/dep_group:baseline"))
_FLAGS = ["CFLAGS", "LDSHAREDFLAGS"]

def _host_paths(value):
    paths = []
    for token in value.split(" "):
        path = token.split("=")[-1]
        for prefix in ("-I", "-L", "-isystem"):
            path = path.removeprefix(prefix)
        if path.startswith("/usr/") or path.startswith("/lib") or path.startswith("/Library/Developer"):
            paths.append(path)
    return paths

def _common(env, action):
    for name in _FLAGS:
        asserts.true(env, action.env.get(name), name + " is empty")
    asserts.false(env, "--cross" in action.argv, "native build ran in cross mode")
    for name, value in action.env.items():
        asserts.equals(env, [], _host_paths(value), "host path in " + name)

def _llvm_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "PySdistNativeBuild")
    if action:
        cc = action.env.get("CC", "")
        asserts.true(env, "/llvm" in cc or "llvm+" in cc, "CC outside the llvm repo: " + cc)
        for name, value in action.env.items():
            asserts.false(env, "dx_gcc" in value, "GCC path in " + name)
        _common(env, action)
        venv = ctx.attr.venv_whl[0][DefaultInfo].files.to_list()[0].root.path
        asserts.equals(env, venv, action.outputs.to_list()[0].root.path, "sdist build forks from the py_venv configuration")
    return analysistest.end(env)

def _xcode_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "PySdistNativeBuild")
    if action:
        cc = action.env.get("CC", "")
        asserts.true(env, "apple_support" in cc, "CC outside the Xcode toolchain: " + cc)
        asserts.true(env, "XCODE_VERSION_OVERRIDE" in action.env, "no XCODE_VERSION_OVERRIDE, so no DEVELOPER_DIR")
        _common(env, action)
    return analysistest.end(env)

def _gcc_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "PySdistNativeBuild")
    if action:
        for name in ["CC", "CXX", "AR"]:
            value = action.env.get(name, "")
            asserts.true(env, "dx_gcc_linux_x86_64" in value, name + " outside the pinned GCC: " + value)
        cc = action.env.get("CC", "").removeprefix("$(EXECROOT)/")
        inputs = [f.path for f in action.inputs.to_list()]
        asserts.true(env, cc in inputs, "CC is not an action input: " + cc)
        _common(env, action)
    return analysistest.end(env)

_VENV_ATTRS = {
    "dep_group": attr.string(default = "sdist-native"),
    "python_version": attr.string(),
    "venv_whl": attr.label(mandatory = True, cfg = python_transition, doc = "The wheel as a py_venv of dep_group configures it."),
}

_llvm_test = analysistest.make(_llvm_impl, attrs = _VENV_ATTRS, config_settings = {_COMPILER: "llvm", _DEP_GROUP: "sdist-native", _BASELINE: ""})
_gcc_test = analysistest.make(_gcc_impl, config_settings = {_COMPILER: "gcc", _DEP_GROUP: "sdist-native", _BASELINE: ""})
_xcode_test = analysistest.make(_xcode_impl, config_settings = {_DEP_GROUP: "sdist-native", _BASELINE: ""})

def sdist_action_tests(name, target):
    """Asserts the toolchain env of the native sdist build under each compiler."""
    tests = []
    linux = platform_constraints("linux_x86_64")
    macos = platform_constraints("macos_arm64")
    for compiler, rule, constraints, attrs in [("llvm", _llvm_test, linux, {"venv_whl": target}), ("gcc", _gcc_test, linux, {}), ("xcode_macos", _xcode_test, macos, {})]:
        test = "%s_%s" % (name, compiler)
        rule(
            name = test,
            size = "small",
            testonly = True,
            target_compatible_with = constraints,
            target_under_test = target,
            **attrs,
        )
        tests.append(test)
    native.test_suite(name = name, tests = tests, testonly = True)
