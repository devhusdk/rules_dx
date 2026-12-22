"""Analysis test that a Windows Swift toolchain's linker_inputs reach the link action."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//core:target_toolchain.bzl", "TARGET_TOOLCHAINS", "target_toolchains")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

def _impl(ctx):
    env = analysistest.begin(ctx)
    links = actions_with_mnemonic(env, "CppLink")
    if not links:
        analysistest.fail(env, "no CppLink action")
        return analysistest.end(env)
    for link in links:
        inputs = [f.basename for f in link.inputs.to_list()]
        asserts.true(
            env,
            ctx.attr.expected_input in inputs,
            "link inputs lack {}: {}".format(ctx.attr.expected_input, inputs),
        )
    return analysistest.end(env)

_test = platform_analysistest(
    _impl,
    attrs = {"expected_input": attr.string(mandatory = True)},
    config_settings = {
        "//command_line_option:platforms": [str(Label("//tools/platforms:windows_x86_64_no_msvc"))],
        TARGET_TOOLCHAINS: target_toolchains(["//core/tests/target_toolchains:swift_windows"]),
    },
)

def windows_linker_inputs_test(name, **kwargs):
    _test(name = name, testonly = True, **kwargs)
