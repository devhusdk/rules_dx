"""Analysis tests for the link line the resolved C++ toolchain builds for macOS."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_tools//tools/cpp:toolchain_utils.bzl", "find_cpp_toolchain", "use_cpp_toolchain")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")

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

def adhoc_signed(args):
    """Returns whether the link line passes -adhoc_codesign to the linker."""
    if "-Wl,-adhoc_codesign" in args:
        return True
    return any([args[i] == "-Xlinker" and args[i + 1] == "-adhoc_codesign" for i in range(len(args) - 1)])

def _signed_impl(ctx):
    env = analysistest.begin(ctx)
    args = analysistest.target_under_test(env)[_LinkArgsInfo].args
    asserts.true(env, adhoc_signed(args), "-adhoc_codesign missing from the link line: %s" % args)
    return analysistest.end(env)

_signed_test = platform_analysistest(
    _signed_impl,
    config_settings = {"//command_line_option:platforms": str(Label("@llvm//platforms:macos_x86_64"))},
)

def macos_link_flags_tests(name):
    """Declares the test that macOS x86_64 links ad-hoc sign with whichever C++ toolchain resolves."""
    macos_link_args(name = name + "_args", testonly = True)
    _signed_test(name = name, target_under_test = ":" + name + "_args")
    starlark_test(
        name = name + "_spelling",
        mode = "load",
        checks = [
            expect_equal("the LLVM spelling signs", adhoc_signed(["-o", "out", "-Wl,-adhoc_codesign"]), True),
            expect_equal("the Xcode spelling signs", adhoc_signed(["-fobjc-link-runtime", "-Xlinker", "-adhoc_codesign", "-Xlinker", "-no_deduplicate"]), True),
            expect_equal("an unsigned link line does not sign", adhoc_signed(["-o", "out", "-Xlinker", "-no_deduplicate"]), False),
            expect_equal("opting out does not sign", adhoc_signed(["-Xlinker", "-no_adhoc_codesign", "-Wl,-no_adhoc_codesign"]), False),
            expect_equal("a dangling -Xlinker does not sign", adhoc_signed(["-adhoc_codesign", "-Xlinker"]), False),
        ],
    )
