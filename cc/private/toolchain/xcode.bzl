"""The Xcode environment of a replayed compile action."""

load("@apple_support//lib:apple_support.bzl", "apple_support")
load("@apple_support//xcode:providers.bzl", "XcodeVersionInfo")

visibility(["//cc/private", "//tools/testing/hermetic"])

XCODE_REPLAY_ATTRS = apple_support.action_required_attrs() | apple_support.platform_constraint_attrs()

def _uses_xcode(action):
    return action.mnemonic == "ObjcCompile" or any(["__BAZEL_XCODE_" in arg for arg in action.argv or []])

def xcode_replay(ctx, action, env):
    """Returns env and the execution requirements to replay action with, adding the Xcode variables that action.env of a C++ compile leaves out."""
    if not _uses_xcode(action):
        return struct(env = env, execution_requirements = {})
    xcode_config = ctx.attr._xcode_config[XcodeVersionInfo]
    platform = apple_support.platform_info_from_rule_ctx(ctx).platform
    return struct(
        env = env | apple_common.apple_host_system_env(xcode_config) | apple_common.target_apple_env(xcode_config, platform),
        execution_requirements = dict(xcode_config.execution_info()),
    )
