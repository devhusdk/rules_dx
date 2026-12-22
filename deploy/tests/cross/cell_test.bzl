"""Analysis test for the cross-built app configuration."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_actions_test")

visibility("private")

def _link_impl(env, actions):
    links = [a for a in actions if a.mnemonic == "CppLink"]
    asserts.equals(env, 1, len(links))
    asserts.true(env, "aarch64-linux-gnu" in links[0].argv, "link argv: " + str(links[0].argv))

aarch64_link_test = platform_actions_test(
    _link_impl,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:linux_arm64"))},
)
