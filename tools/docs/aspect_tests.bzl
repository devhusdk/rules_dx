"""Analysis test that dx docs finds each output group it requests on a target without docs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load(":aspect.bzl", "real_docs_aspect")

visibility("private")

def _no_docs_impl(env, target):
    groups = target[OutputGroupInfo]
    for name in ["dx_results", "dx_docs_sites", "dx_docs_shards"]:
        asserts.true(env, name in groups, "want the output group " + name)
        asserts.equals(env, [], groups[name].to_list() if name in groups else [], name)

no_docs_test = target_test(_no_docs_impl, extra_target_under_test_aspects = [real_docs_aspect])
