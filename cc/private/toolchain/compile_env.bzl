"""The environment of a replayed compile action of cl.exe."""

load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load(":bindings.bzl", "cc_toolchain_identity", "cc_toolchain_info")

visibility(["//cc/private", "//tools/testing", "//tools/testing/hermetic"])

def cl_compile_env(ctx):
    """Returns the variables, INCLUDE among them, that the C++ toolchain sets for cl.exe and clang-cl and that action.env of a compile leaves out, or none for another compiler."""
    if cc_toolchain_identity(ctx).driver != "msvc":
        return {}
    cc_toolchain = cc_toolchain_info(ctx)
    config = cc_common.configure_features(ctx = ctx, cc_toolchain = cc_toolchain)
    variables = cc_common.create_compile_variables(
        feature_configuration = config,
        cc_toolchain = cc_toolchain,
        source_file = "a.c",
        output_file = "a.obj",
    )
    return cc_common.get_environment_variables(feature_configuration = config, action_name = ACTION_NAMES.cpp_compile, variables = variables)
