"""Analysis test that the PowerShell docs aspect documents a library and skips a program."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load("//tools/docs/powershell:aspect.bzl", "real_powershell_docs_aspect")

visibility(["//powershell/tests/fixtures/hello"])

def _docs_shards_impl(env, target):
    groups = target[OutputGroupInfo] if OutputGroupInfo in target else None
    shards = getattr(groups, "dx_docs_shards", depset()).to_list()
    asserts.equals(env, env.ctx.attr.shards, len(shards), "dx_docs_shards of " + str(target.label))

powershell_docs_shards_test = target_test(
    _docs_shards_impl,
    attrs = {"shards": attr.int(mandatory = True)},
    extra_target_under_test_aspects = [real_powershell_docs_aspect],
)
