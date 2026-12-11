"""ansible_library ownership proofs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:owns_class_test.bzl", "owns_class_test")
load("//core/private/testing:defs.bzl", "target_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")

mixed_split_test = owns_class_test("ansible", ["main.yml"], others = {"yaml": ["data.yml"]})

def _plain_yaml_impl(env, target):
    direct = target[QualitySourcesInfo].direct_sources
    asserts.equals(env, ["yaml"], sorted(direct.keys()))

plain_yaml_test = target_test(_plain_yaml_impl)
