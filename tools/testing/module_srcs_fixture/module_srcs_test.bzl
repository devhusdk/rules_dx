"""Analysis test for module_srcs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

def _files_impl(env, target):
    files = sorted([file.basename for file in target[DefaultInfo].files.to_list()])
    asserts.equals(env, ["BUILD.bazel", "kept_test.patch", "module_srcs_test.bzl"], files)

module_srcs_files_test = target_test(_files_impl)
