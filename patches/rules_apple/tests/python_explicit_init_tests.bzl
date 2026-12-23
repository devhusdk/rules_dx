"""Analysis test that rules_python generates no __init__.py for a Python tool."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

def _impl(ctx):
    env = analysistest.begin(ctx)
    runfiles = analysistest.target_under_test(env)[DefaultInfo].default_runfiles
    asserts.equals(env, [], runfiles.empty_filenames.to_list(), "generated __init__.py files")
    return analysistest.end(env)

explicit_init_test = analysistest.make(_impl)
