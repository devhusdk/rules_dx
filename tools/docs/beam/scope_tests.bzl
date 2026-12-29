"""Analysis tests that the BEAM docs aspect shards Erlang and Elixir apps and skips other rules."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load(":aspect.bzl", "real_beam_docs_aspect")

visibility(["//tools/docs/elixir/fixture", "//tools/docs/erlang/fixture"])

def _impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    groups = target[OutputGroupInfo] if OutputGroupInfo in target else None
    shards = getattr(groups, "dx_docs_shards", depset()).to_list() if groups else []
    asserts.equals(env, ctx.attr.shards, len(shards), "dx_docs_shards of " + str(target.label))
    return analysistest.end(env)

_NO_BEAM = str(Label("//tools/platforms:linux_riscv64"))

_ATTRS = {"shards": attr.int(mandatory = True)}

beam_docs_shards_test = platform_analysistest(
    _impl,
    attrs = _ATTRS,
    extra_target_under_test_aspects = [real_beam_docs_aspect],
)

beam_docs_skip_without_beam_test = platform_analysistest(
    _impl,
    attrs = _ATTRS,
    config_settings = {
        "//command_line_option:host_platform": _NO_BEAM,
        "//command_line_option:platforms": [_NO_BEAM],
    },
    extra_target_under_test_aspects = [real_beam_docs_aspect],
    cross_tests = True,
)
