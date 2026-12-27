"""Analysis test for the dependency beams an app exports."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//erlang/private:providers.bzl", "BeamInfo")

visibility([
    "//elixir/tests/fixtures/runtime",
    "//erlang/tests/fixtures/erlang_app",
])

def _beam_deps_impl(ctx):
    env = analysistest.begin(ctx)
    deps = analysistest.target_under_test(env)[BeamInfo].deps.to_list()
    asserts.equals(env, ctx.attr.beams, sorted([f.basename for f in deps]))
    return analysistest.end(env)

_beam_deps_test = analysistest.make(_beam_deps_impl, attrs = {"beams": attr.string_list()})

def erlang_beam_deps_test(name, target, beams):
    """Asserts BeamInfo.deps holds each beam of every app `target` needs and its PLTs lack once, and no other file of those apps."""
    _beam_deps_test(name = name, size = "small", target_under_test = target, beams = beams)
