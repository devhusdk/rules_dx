"""rego_library ownership and provider proofs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:owns_class_test.bzl", "owns_class_test")
load("//core/private/testing:defs.bzl", "target_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//rego/private:providers.bzl", "RegoInfo")
load("//tools/testing:analysis_actions.bzl", "file_writes_named")

owns_rego_class_test = owns_class_test("rego", ["app.rego"])

def _transitive_context_impl(env, target):
    info = target[RegoInfo]
    asserts.equals(env, ["app.rego", "lib.rego"], sorted([f.basename for f in info.transitive_srcs.to_list()]))
    asserts.equals(env, ["data.json"], [f.basename for f in info.transitive_data.to_list()])

transitive_context_test = target_test(_transitive_context_impl)

def _test_sources_impl(env, target):
    direct = target[QualitySourcesInfo].direct_sources
    asserts.equals(env, ["app_test.rego"], [f.basename for f in direct["rego"].to_list()])
    info = target[RegoInfo]
    asserts.equals(env, ["app_test.rego"], [f.basename for f in info.transitive_srcs.to_list() if f.basename.endswith("_test.rego")])
    asserts.true(env, "app.rego" in [f.basename for f in info.transitive_srcs.to_list()])

test_sources_test = target_test(_test_sources_impl)

def _test_descriptor_impl(env, target):
    manifest = target[OutputGroupInfo].rego_test_manifest.to_list()[0]
    asserts.true(env, manifest.basename.endswith("_rego_test.manifest"))
    writes = file_writes_named(env, manifest.basename)
    asserts.equals(env, 1, len(writes), "expected one FileWrite of " + manifest.basename)
    content = writes[0].content if writes else ""
    staged = sorted([line.split("\t")[1] for line in content.splitlines() if line.startswith("file=")])
    asserts.equals(env, [
        "rego/tests/fixtures/policy/app/app.rego",
        "rego/tests/fixtures/policy/app/app_test.rego",
        "rego/tests/fixtures/policy/data.json",
        "rego/tests/fixtures/policy/lib/lib.rego",
    ], staged, "staged destinations")

test_descriptor_test = target_test(_test_descriptor_impl)
