"""Analysis tests for the link line the hermetic LLVM toolchain builds for macOS."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_tools//tools/cpp:toolchain_utils.bzl", "find_cpp_toolchain", "use_cpp_toolchain")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//core:platform_analysistest.bzl", "platform_analysistest")

_LinkArgsInfo = provider(doc = "The arguments of an executable link.", fields = ["args"])

def _link_args_impl(ctx):
    cc_toolchain = find_cpp_toolchain(ctx)
    config = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    variables = cc_common.create_link_variables(
        cc_toolchain = cc_toolchain,
        feature_configuration = config,
        output_file = "out",
        is_linking_dynamic_library = False,
    )
    args = cc_common.get_memory_inefficient_command_line(
        feature_configuration = config,
        action_name = ACTION_NAMES.cpp_link_executable,
        variables = variables,
    )
    return [_LinkArgsInfo(args = args)]

macos_link_args = rule(
    implementation = _link_args_impl,
    fragments = ["cpp"],
    toolchains = use_cpp_toolchain(),
)

def _signed_impl(ctx):
    env = analysistest.begin(ctx)
    args = analysistest.target_under_test(env)[_LinkArgsInfo].args
    asserts.true(env, "-Wl,-adhoc_codesign" in args, "-Wl,-adhoc_codesign missing from the link line: %s" % args)
    return analysistest.end(env)

_signed_test = platform_analysistest(
    _signed_impl,
    config_settings = {"//command_line_option:platforms": str(Label("@llvm//platforms:macos_x86_64"))},
)

def macos_link_flags_tests(name):
    """Declares the test that macOS x86_64 links of the hermetic LLVM toolchain ad-hoc sign.

    Args:
        name: Name of the test.
    """
    macos_link_args(name = name + "_args", tags = ["manual"], testonly = True)
    _signed_test(name = name, target_under_test = ":" + name + "_args")
