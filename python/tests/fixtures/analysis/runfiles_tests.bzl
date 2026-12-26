"""Analysis tests for what a python target carries in its runfiles."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:defs.bzl", "target_test")
load("//python:defs.bzl", "python_binary")

visibility("private")

def _runfiles_names(env):
    target = analysistest.target_under_test(env)
    return [f.basename for f in target[DefaultInfo].default_runfiles.files.to_list()]

def _declared_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.true(env, "dep.py" in _runfiles_names(env), "declared dependency missing from runfiles")
    return analysistest.end(env)

def _undeclared_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.false(env, "dep.py" in _runfiles_names(env), "undeclared dependency found in runfiles")
    return analysistest.end(env)

declared_dep_test = analysistest.make(_declared_impl)
_undeclared_dep_test = analysistest.make(_undeclared_impl)

def undeclared_dep_test(name, src, size):
    """Checks a binary whose `src` imports a module that its deps leave out."""
    python_binary(
        name = name + "_binary",
        srcs = [src],
        main = src,
        tags = ["manual"],
    )
    _undeclared_dep_test(
        name = name,
        size = size,
        target_under_test = name + "_binary",
    )

def _no_click_impl(env, target):
    bad = [f.short_path for f in target[DefaultInfo].default_runfiles.files.to_list() if "/click/" in f.short_path]
    asserts.equals(env, [], bad, "click found in runfiles")

no_click_runfiles_test = target_test(_no_click_impl)
