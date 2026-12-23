"""Analysis test that the Python docs aspect documents a library with min_os under the name the user wrote."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load("//tools/testing:analysis_actions.bzl", "flag_values")
load(":aspect.bzl", "real_python_docs_aspect")

visibility(["//tools/docs/python/fixture"])

def _check(env, target):
    packages = [flag_values(action.argv[2:]).get("--package") for action in target.actions if action.mnemonic == "DxDocsPythonExtract"]
    asserts.equals(env, [["newlib"]], packages)

python_docs_min_os_test = target_test(
    _check,
    extra_target_under_test_aspects = [real_python_docs_aspect],
)
