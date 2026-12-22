"""Analysis tests for thrift_library."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:failure_test.bzl", "failure_test")
load("//core/codegen:codegen_tests.bzl", "codegen_shared_schema_test")
load("//core/testing:defs.bzl", "target_test")
load("//thrift/private:codegen.bzl", "thrift_cc_library", "thrift_rust_library")
load("//thrift/private:defs.bzl", "ThriftInfo", "thrift_library")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

def _closure_impl(env, target):
    info = target[ThriftInfo]
    paths = sorted([i.path for i in info.transitive_imports.to_list()])
    asserts.equals(env, ["thrift/tests/fixtures/closure/base.thrift", "thrift/tests/fixtures/closure/top.thrift"], paths)
    asserts.equals(env, ["top.thrift"], [f.basename for f in info.direct_srcs])
    asserts.equals(env, ["base.thrift", "top.thrift"], sorted([f.basename for f in info.transitive_srcs.to_list()]))

_closure_test = target_test(_closure_impl)

def _chain_impl(env, target):
    info = target[ThriftInfo]
    symlinks = actions_with_mnemonic(env, "Symlink")
    asserts.equals(env, ["leaf.thrift"], [f.basename for a in symlinks for f in a.outputs.to_list()])
    asserts.equals(env, ["base.thrift", "leaf.thrift", "top.thrift"], sorted([f.basename for f in info.staged.to_list()]))
    asserts.equals(env, 1, len(info.stage_roots.to_list()))

_chain_test = target_test(_chain_impl)

def _modules_impl(env, target):
    files = target[DefaultInfo].files.to_list()
    asserts.equals(env, env.ctx.attr.files, sorted([f.basename for f in files]))

_modules_test = target_test(_modules_impl, attrs = {"files": attr.string_list(mandatory = True, doc = "Sorted names of the files of the crate.")})

def thrift_library_tests(name):
    """Instantiates the thrift_library analysis tests."""
    thrift_library(name = name + "_base", srcs = ["fixtures/closure/base.thrift"], tags = ["manual"])
    thrift_library(name = name + "_top", srcs = ["fixtures/closure/top.thrift"], deps = [":" + name + "_base"], tags = ["manual"])
    _closure_test(name = name + "_closure_test", target_under_test = ":" + name + "_top", size = "small")
    thrift_library(name = name + "_leaf", srcs = ["fixtures/closure/leaf.thrift"], deps = [":" + name + "_top"], tags = ["manual"])
    _chain_test(name = name + "_chain_test", target_under_test = ":" + name + "_leaf", size = "small")
    thrift_library(name = name + "_base_again", srcs = ["fixtures/closure/base.thrift"], deps = ["//thrift/tests/fixtures/base"], tags = ["manual"])
    thrift_cc_library(name = name + "_shared_cc", deps = [":" + name + "_base", ":" + name + "_base_again"], tags = ["manual"])
    codegen_shared_schema_test(name = name + "_shared_schema_test", target_under_test = ":" + name + "_shared_cc", output = "thrift/tests/fixtures/closure/base.thrift", size = "small")
    thrift_library(name = name + "_external", srcs = ["@dx_thrift//:sample_schema"], tags = ["manual"])
    failure_test(name = name + "_external_test", size = "small", target = ":" + name + "_external", expected_failure_substring = "cross-repo thrift schemas are unsupported")
    thrift_library(name = name + "_camel", srcs = ["fixtures/naming/SharedTypes.thrift"], tags = ["manual"])
    thrift_rust_library(name = name + "_camel_rs", library = ":" + name + "_camel", tags = ["manual"])
    _modules_test(name = name + "_camel_module_test", target_under_test = ":" + name + "_camel_rs_generated", files = ["lib.rs", "shared_types.rs"], size = "small")
    thrift_library(name = name + "_shared", deps = [":" + name + "_base", ":" + name + "_base_again"], tags = ["manual"])
    thrift_rust_library(name = name + "_shared_rs", library = ":" + name + "_shared", tags = ["manual"])
    _modules_test(name = name + "_shared_module_test", target_under_test = ":" + name + "_shared_rs_generated", files = ["base.rs", "common.rs", "lib.rs"], size = "small")
    thrift_library(name = name + "_clash", srcs = ["fixtures/naming/common.thrift"], deps = ["//thrift/tests/fixtures/base"], tags = ["manual"])
    thrift_rust_library(name = name + "_clash_rs", library = ":" + name + "_clash", tags = ["manual"])
    failure_test(name = name + "_clash_rs_test", size = "small", target = ":" + name + "_clash_rs_generated", expected_failure_substring = "both generate common.rs")
    thrift_cc_library(name = name + "_clash_cc", deps = [":" + name + "_clash"], tags = ["manual"])
    failure_test(name = name + "_clash_cc_test", size = "small", target = ":" + name + "_clash_cc", expected_failure_substring = "both generate common_types.h")
    thrift_library(name = name + "_dotted", srcs = ["fixtures/naming/v1.2.thrift"], tags = ["manual"])
    thrift_rust_library(name = name + "_dotted_rs", library = ":" + name + "_dotted", tags = ["manual"])
    failure_test(name = name + "_dotted_module_test", size = "small", target = ":" + name + "_dotted_rs_generated", expected_failure_substring = "generates module v1.2, which is not a Rust identifier")
    native.test_suite(name = name, tests = [":" + name + "_closure_test", ":" + name + "_chain_test", ":" + name + "_shared_schema_test", ":" + name + "_external_test", ":" + name + "_camel_module_test", ":" + name + "_shared_module_test", ":" + name + "_clash_rs_test", ":" + name + "_clash_cc_test", ":" + name + "_dotted_module_test"])
