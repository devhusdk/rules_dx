"""Building blocks for proofs that a non-default SDK gets its own toolchain."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:failure_test.bzl", "failure_test_rule")

visibility("//...")

SdkInfo = provider(doc = "The SDK a probe's toolchain was made for.", fields = {"sdk": "The name."})

def _other_sdk_toolchain_impl(ctx):
    return [platform_common.ToolchainInfo(sdk = ctx.attr.sdk)]

other_sdk_toolchain = rule(
    implementation = _other_sdk_toolchain_impl,
    doc = "A toolchain standing for the SDK `sdk`.",
    attrs = {"sdk": attr.string(mandatory = True)},
)

def probe_rule(toolchain_type):
    """A rule reporting the SDK of the `toolchain_type` toolchain it resolves."""

    def impl(ctx):
        return [SdkInfo(sdk = ctx.toolchains[toolchain_type].sdk)]

    return rule(implementation = impl, toolchains = [toolchain_type])

def _resolves_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, "other", analysistest.target_under_test(env)[SdkInfo].sdk)
    return analysistest.end(env)

def resolves_test_rule(flag, toolchain):
    """An analysis test that a probe resolves `toolchain` when `flag` is `other`."""
    return analysistest.make(
        _resolves_impl,
        config_settings = {
            flag: "other",
            "//command_line_option:extra_toolchains": [toolchain],
        },
    )

def unregistered_test_rule():
    """An analysis test that the target a toolchain row resolves for an unserved SDK fails."""
    return failure_test_rule()
