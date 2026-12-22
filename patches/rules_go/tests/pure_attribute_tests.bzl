"""Analysis test that the pure attribute disables cgo for its target while it links with the Go SDK every other Go target uses."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_go//go:def.bzl", "GoSDK")

visibility("private")

_CGO_PLATFORM = {"//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64"))}

def _impl(ctx):
    env = analysistest.begin(ctx)
    cases = [
        (analysistest.target_under_test(env), "0"),
        (ctx.attr.sibling[0], "1"),
    ]
    for target, cgo_enabled in cases:
        links = [a for a in target.actions if a.mnemonic == "GoLink"]
        asserts.equals(env, 1, len(links), "{} has one link".format(target.label))
        asserts.equals(env, cgo_enabled, links[0].env.get("CGO_ENABLED"), "{} links with CGO_ENABLED".format(target.label))
        asserts.true(env, ctx.attr.sdk[GoSDK].package_list in links[0].inputs.to_list(), "{} reads a Go SDK analyzed outside the shared exec configuration".format(target.label))
    return analysistest.end(env)

_pure_attribute_exec_tools_shared_test = analysistest.make(
    _impl,
    attrs = {
        "sdk": attr.label(mandatory = True, providers = [GoSDK], cfg = "exec"),
        "sibling": attr.label(mandatory = True, cfg = analysis_test_transition(settings = _CGO_PLATFORM)),
    },
    config_settings = _CGO_PLATFORM,
)

def pure_attribute_exec_tools_shared_test(name, sdk, sibling, target_under_test):
    """Asserts the pure target under test links without cgo and its sibling with cgo, both with the Go SDK of the shared exec configuration."""
    _pure_attribute_exec_tools_shared_test(name = name, size = "small", sdk = sdk, sibling = sibling, target_under_test = target_under_test)
