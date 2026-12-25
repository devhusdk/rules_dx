"""Analysis tests for capnproto_library."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//capnproto/private:codegen.bzl", "capnproto_cc_aspect", "capnproto_cc_library", "capnproto_java_aspect", "capnproto_rust_library")
load("//capnproto/private:defs.bzl", "capnproto_library", "std_import_path")
load("//capnproto/private:providers.bzl", "CapnprotoInfo")
load("//core:failure_test.bzl", "failure_test")
load("//core:platform_key.bzl", "target_is_windows", "windows_os_attr")
load("//core:stage.bzl", "schema_root")
load("//core/codegen:codegen_tests.bzl", "codegen_files_test", "codegen_shared_schema_test")
load("//core/testing:defs.bzl", "target_test")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")
load("//tools/testing:path_mapping.bzl", "path_mapped_actions_rule", "path_mapped_actions_test")

visibility("private")

def _closure_impl(env, target):
    info = target[CapnprotoInfo]
    paths = sorted([i.path for i in info.transitive_imports.to_list()])
    asserts.equals(env, ["capnproto/tests/fixtures/closure/base.capnp", "capnproto/tests/fixtures/closure/top.capnp"], [p for p in paths if not p.startswith("capnp/")])
    std = [p for p in paths if p.startswith("capnp/")]
    for expected in ["capnp/c++.capnp", "capnp/compat/json.capnp", "capnp/schema.capnp"]:
        asserts.true(env, expected in std, "missing standard import " + expected)
    asserts.equals(env, ["top.capnp"], [f.basename for f in info.direct_srcs])
    asserts.equals(env, ["base.capnp", "top.capnp"], sorted([f.basename for f in info.transitive_srcs.to_list()]))
    asserts.equals(env, "capnp/compat/json.capnp", std_import_path("../+http_archive+dx_capnproto/src/capnp/compat/json.capnp"))
    asserts.equals(env, "capnp/java.capnp", std_import_path("../+http_archive+dx_capnproto_java/compiler/src/main/schema/capnp/java.capnp"))

_closure_test = target_test(_closure_impl)

def _chain_impl(env, target):
    info = target[CapnprotoInfo]
    symlinks = actions_with_mnemonic(env, "Symlink")
    asserts.equals(env, ["leaf.capnp"], [f.basename for a in symlinks for f in a.outputs.to_list()])
    own = [f for f in info.staged.to_list() if "/_capnp_stage/" in f.path]
    asserts.equals(env, ["base.capnp", "leaf.capnp", "top.capnp"], sorted([f.basename for f in own]))
    roots = {schema_root(entry): None for entry in info.transitive_imports.to_list()}.keys()
    asserts.equals(env, [schema_root(entry) for entry in info.direct_imports], [r for r in roots if not r.endswith("/_capnp_std")])

_chain_test = target_test(_chain_impl)

_cc_path_mapping_test = path_mapped_actions_rule(aspects = [capnproto_cc_aspect])

def _cc_standard_impl(ctx):
    env = analysistest.begin(ctx)
    compiles = [action.argv for action in analysistest.target_under_test(env).actions if action.mnemonic == "CppCompile"]
    asserts.true(env, len(compiles) > 0, "no CppCompile action")
    expected = "/std:c++17" if target_is_windows(ctx) else "-std=c++17"
    for argv in compiles:
        asserts.equals(env, expected, [arg for arg in argv if arg.startswith(("/std:", "-std="))][-1])
    return analysistest.end(env)

_cc_standard_test = analysistest.make(
    _cc_standard_impl,
    attrs = {"_windows_os": windows_os_attr()},
    extra_target_under_test_aspects = [capnproto_cc_aspect],
)

_java_path_mapping_test = path_mapped_actions_rule(aspects = [capnproto_java_aspect])

def capnp_library_tests(name):
    """Instantiates the capnproto_library analysis tests."""
    capnproto_library(name = name + "_base", srcs = ["fixtures/closure/base.capnp"], tags = ["manual"])
    capnproto_library(name = name + "_top", srcs = ["fixtures/closure/top.capnp"], deps = [":" + name + "_base"], tags = ["manual"])
    _closure_test(name = name + "_closure_test", target_under_test = ":" + name + "_top", size = "small")
    capnproto_library(name = name + "_leaf", srcs = ["fixtures/closure/leaf.capnp"], deps = [":" + name + "_top"], tags = ["manual"])
    _chain_test(name = name + "_chain_test", target_under_test = ":" + name + "_leaf", size = "small")
    capnproto_library(name = name + "_base_again", srcs = ["fixtures/closure/base.capnp"], deps = ["//capnproto/tests/fixtures/base"], tags = ["manual"])
    capnproto_cc_library(name = name + "_shared_cc", deps = [":" + name + "_base", ":" + name + "_base_again"], tags = ["manual"])
    codegen_shared_schema_test(name = name + "_shared_schema_test", target_under_test = ":" + name + "_shared_cc", output = "capnproto/tests/fixtures/closure/base.capnp.h", size = "small")
    capnproto_library(name = name + "_external", srcs = ["//capnproto:std"], tags = ["manual"])
    failure_test(name = name + "_external_test", size = "small", target = ":" + name + "_external", expected_failure_substring = "cross-repo capnp schemas are unsupported")
    capnproto_library(name = name + "_dashed", srcs = ["fixtures/naming/two-factor.capnp"], tags = ["manual"])
    capnproto_rust_library(name = name + "_dashed_rs", library = ":" + name + "_dashed", tags = ["manual"])
    codegen_files_test(name = name + "_dashed_module_test", target_under_test = ":" + name + "_dashed_rs_generated", files = ["lib.rs", "two_factor_capnp.rs"], size = "small")
    capnproto_library(name = name + "_digit", srcs = ["fixtures/naming/2fa.capnp"], tags = ["manual"])
    capnproto_rust_library(name = name + "_digit_rs", library = ":" + name + "_digit", tags = ["manual"])
    failure_test(name = name + "_digit_module_test", size = "small", target = ":" + name + "_digit_rs_generated", expected_failure_substring = "generates module 2fa_capnp, which is not a Rust identifier")
    _cc_path_mapping_test(name = name + "_cc_path_mapping_test", target_under_test = ":" + name + "_top", mnemonics = ["CapnpCpp"], size = "small")
    _cc_standard_test(name = name + "_cc_standard_test", target_under_test = ":" + name + "_top", size = "small")
    _java_path_mapping_test(name = name + "_java_path_mapping_test", target_under_test = ":" + name + "_top", mnemonics = ["CapnpJava", "CapnpJavaSrcjar"], size = "small")
    path_mapped_actions_test(name = name + "_rs_path_mapping_test", target_under_test = ":" + name + "_dashed_rs_generated", mnemonics = ["CapnpRust"], size = "small")
    native.test_suite(name = name, tests = [":" + name + "_closure_test", ":" + name + "_chain_test", ":" + name + "_shared_schema_test", ":" + name + "_external_test", ":" + name + "_dashed_module_test", ":" + name + "_digit_module_test", ":" + name + "_cc_path_mapping_test", ":" + name + "_cc_standard_test", ":" + name + "_java_path_mapping_test", ":" + name + "_rs_path_mapping_test"])
