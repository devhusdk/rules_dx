"""Analysis test that a Go binary with pure = "on" links with the Go SDK every other Go target uses."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_go//go:def.bzl", "GoSDK")

def _impl(ctx):
    env = analysistest.begin(ctx)
    links = [a for a in analysistest.target_actions(env) if a.mnemonic == "GoLink"]
    asserts.equals(env, 1, len(links))
    asserts.true(env, ctx.attr.sdk[GoSDK].package_list in links[0].inputs.to_list(), "the link reads a Go SDK analyzed outside the shared exec configuration")
    return analysistest.end(env)

_pure_attribute_exec_tools_shared_test = analysistest.make(
    _impl,
    attrs = {"sdk": attr.label(mandatory = True, providers = [GoSDK], cfg = "exec")},
)

def pure_attribute_exec_tools_shared_test(name, sdk, target_under_test):
    """Asserts the target under test links with the Go SDK of the exec configuration without the pure attribute."""
    _pure_attribute_exec_tools_shared_test(name = name, size = "small", sdk = sdk, target_under_test = target_under_test)
