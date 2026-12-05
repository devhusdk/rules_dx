"""rego_library ownership and provider proofs."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:owns_class_test.bzl", "owns_class_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//rego/private:providers.bzl", "RegoInfo")

owns_rego_class_test = owns_class_test("rego", ["app.rego"])

def _transitive_context_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[RegoInfo]
    asserts.equals(env, ["app.rego", "lib.rego"], sorted([f.basename for f in info.transitive_srcs.to_list()]))
    asserts.equals(env, ["data.json"], [f.basename for f in info.transitive_data.to_list()])
    return analysistest.end(env)

transitive_context_test = analysistest.make(_transitive_context_impl)

def _test_sources_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    direct = target[QualitySourcesInfo].direct_sources
    asserts.equals(env, ["app_test.rego"], [f.basename for f in direct["rego"].to_list()])
    info = target[RegoInfo]
    asserts.equals(env, ["app_test.rego"], [f.basename for f in info.transitive_srcs.to_list() if f.basename.endswith("_test.rego")])
    asserts.true(env, "app.rego" in [f.basename for f in info.transitive_srcs.to_list()])
    return analysistest.end(env)

test_sources_test = analysistest.make(_test_sources_impl)

def _test_descriptor_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    manifest = target[OutputGroupInfo].rego_test_manifest.to_list()[0]
    asserts.true(env, manifest.basename.endswith("_rego_test.manifest"))
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic == "FileWrite"]
    content = actions[0].content
    asserts.true(env, "\trego/tests/fixtures/policy/data.json\n" in content)
    asserts.true(env, "\trego/tests/fixtures/policy/lib/lib.rego\n" in content)
    asserts.true(env, "\trego/tests/fixtures/policy/app/app_test.rego\n" in content)
    return analysistest.end(env)

test_descriptor_test = analysistest.make(_test_descriptor_impl)
