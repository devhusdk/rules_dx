"""Analysis test that pins the file a js_binary runs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility(["//javascript/...", "//typescript/..."])

_EntryPointInfo = provider(
    doc = "The files a js_binary runs.",
    fields = {"basenames": "Base names of the entry_point files."},
)

def _entry_point_aspect_impl(_target, ctx):
    return [_EntryPointInfo(basenames = [f.basename for f in ctx.rule.files.entry_point])]

_entry_point_aspect = aspect(
    implementation = _entry_point_aspect_impl,
    doc = "Reads the entry_point of a js_binary.",
)

def _entry_point_impl(env, target):
    asserts.equals(env, [env.ctx.attr.entry_point], target[_EntryPointInfo].basenames)

entry_point_test = target_test(
    _entry_point_impl,
    attrs = {"entry_point": attr.string(mandatory = True)},
    extra_target_under_test_aspects = [_entry_point_aspect],
)
