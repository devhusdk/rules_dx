"""Analysis tests for avro_library."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//avro/private:codegen.bzl", "avro_cc_aspect")
load("//avro/private:defs.bzl", "avro_library")
load("//avro/private:missing.bzl", "dx_missing_avro_cpp")
load("//avro/private:providers.bzl", "AvroInfo")
load("//core:failure_test.bzl", "failure_test")
load("//core/testing:defs.bzl", "target_test")
load("//tools/testing:path_mapping.bzl", "path_mapped_actions_rule")

visibility("private")

def _closure_impl(env, target):
    info = target[AvroInfo]
    asserts.equals(env, ["top.avdl"], [f.basename for f in info.direct_srcs])
    asserts.equals(env, ["base.avsc", "top.avdl"], sorted([f.basename for f in info.transitive_srcs.to_list()]))

_closure_test = target_test(_closure_impl)

avro_cc_path_mapping_test = path_mapped_actions_rule(aspects = [avro_cc_aspect])

def avro_library_tests(name):
    """Instantiates the avro_library analysis tests."""
    avro_library(name = name + "_base", srcs = ["fixtures/closure/base.avsc"], tags = ["manual"])
    avro_library(name = name + "_top", srcs = ["fixtures/closure/top.avdl"], deps = [":" + name + "_base"], tags = ["manual"])
    _closure_test(name = name + "_closure_test", target_under_test = ":" + name + "_top", size = "small")
    avro_library(name = name + "_wrong", srcs = ["fixtures/closure/wrong.txt"], tags = ["manual"])
    failure_test(name = name + "_extension_test", size = "small", target = ":" + name + "_wrong", expected_failure_substring = "is misplaced here")
    dx_missing_avro_cpp(name = name + "_missing", tags = ["manual"])
    failure_test(name = name + "_missing_test", size = "small", target = ":" + name + "_missing", expected_failure_substring = "override_repo")
    native.test_suite(name = name, tests = [":" + name + "_closure_test", ":" + name + "_extension_test", ":" + name + "_missing_test"])
