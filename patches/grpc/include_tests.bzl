"""Analysis test for the include directories grpc puts on its libraries."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")

_CHECKED_IN_UPB_DIRS = ["src/core/ext/upb-gen", "src/core/ext/upbdefs-gen"]

def _no_checked_in_upb_includes_impl(ctx):
    env = analysistest.begin(ctx)
    context = analysistest.target_under_test(env)[CcInfo].compilation_context
    directories = context.includes.to_list() + context.system_includes.to_list() + context.quote_includes.to_list() + context.external_includes.to_list()
    for directory in directories:
        for checked_in in _CHECKED_IN_UPB_DIRS:
            asserts.false(env, directory.endswith(checked_in), "include path " + directory + " exposes grpc's checked-in upb output")
    return analysistest.end(env)

_no_checked_in_upb_includes_test = analysistest.make(_no_checked_in_upb_includes_impl)

def grpc_include_tests(name, target):
    """Asserts a grpc library puts no checked-in upb output directory on its include path."""
    _no_checked_in_upb_includes_test(name = name, size = "small", target_under_test = target)
