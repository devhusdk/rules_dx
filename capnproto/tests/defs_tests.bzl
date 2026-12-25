"""Analysis tests for capnproto_library."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//capnproto/private:codegen.bzl", "capnproto_cc_aspect", "capnproto_cc_library", "capnproto_java_aspect", "capnproto_rust_library")
load("//capnproto/private:defs.bzl", "capnproto_library", "std_import_path")
load("//capnproto/private:providers.bzl", "CapnprotoInfo")
load("//core:failure_test.bzl", "failure_test")
load("//core:platform_analysistest.bzl", "platform_analysistest")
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

def _cxx_standard_impl(ctx):
    env = analysistest.begin(ctx)
    compiles = [action.argv for action in analysistest.target_under_test(env).actions if action.mnemonic == "CppCompile"]
    asserts.true(env, len(compiles) > 0, "no CppCompile action")
    for argv in compiles:
        standard = [arg for arg in argv if arg.startswith(("/std:", "-std="))][-1]
        asserts.true(env, standard in ctx.attr.standards, "%s is not one of %s" % (standard, ctx.attr.standards))
    return analysistest.end(env)

def _cxx_standard_rule(config_settings, aspects = []):
    return platform_analysistest(
        _cxx_standard_impl,
        attrs = {"standards": attr.string_list(mandatory = True)},
        config_settings = config_settings,
        extra_target_under_test_aspects = aspects,
    )

def _user_standard(toolchain, standard):
    return {
        "//command_line_option:cxxopt": [standard],
        "//command_line_option:extra_toolchains": [str(Label("//cc/tests/fixtures/external_toolchain:" + toolchain))],
        "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64")),
    }

_NO_USER_STANDARD = {"//command_line_option:cxxopt": []}
_CLANG_CL_USER_STANDARD = _user_standard("clang_cl_toolchain", "/std:c++20")
_GNU_USER_STANDARD = _user_standard("generated_tool_toolchain", "-std=c++20")
_MSVC_CL_USER_STANDARD = _user_standard("msvc_cl_toolchain", "/std:c++20")

_default_schema_test = _cxx_standard_rule(_NO_USER_STANDARD, [capnproto_cc_aspect])
_clang_cl_schema_test = _cxx_standard_rule(_CLANG_CL_USER_STANDARD, [capnproto_cc_aspect])
_gnu_schema_test = _cxx_standard_rule(_GNU_USER_STANDARD, [capnproto_cc_aspect])
_msvc_cl_schema_test = _cxx_standard_rule(_MSVC_CL_USER_STANDARD, [capnproto_cc_aspect])
_default_tool_test = _cxx_standard_rule(_NO_USER_STANDARD)
_clang_cl_tool_test = _cxx_standard_rule(_CLANG_CL_USER_STANDARD)
_gnu_tool_test = _cxx_standard_rule(_GNU_USER_STANDARD)
_msvc_cl_tool_test = _cxx_standard_rule(_MSVC_CL_USER_STANDARD)

_CXX_STANDARD_TESTS = {
    "clang_cl": (_clang_cl_schema_test, _clang_cl_tool_test, ["/std:c++20"]),
    "default": (_default_schema_test, _default_tool_test, ["/std:c++17", "-std=c++17"]),
    "gnu": (_gnu_schema_test, _gnu_tool_test, ["-std=c++20"]),
    "msvc_cl": (_msvc_cl_schema_test, _msvc_cl_tool_test, ["/std:c++20"]),
}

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
    standard_tests = []
    for compiler, (schema_test, tool_test, standards) in _CXX_STANDARD_TESTS.items():
        schema_test(name = name + "_" + compiler + "_schema_standard_test", size = "small", standards = standards, target_under_test = ":" + name + "_top")
        tool_test(name = name + "_" + compiler + "_tool_standard_test", size = "small", standards = standards, target_under_test = "@dx_capnproto_java//:capnpc-java")
        standard_tests += [":" + name + "_" + compiler + "_schema_standard_test", ":" + name + "_" + compiler + "_tool_standard_test"]
    _java_path_mapping_test(name = name + "_java_path_mapping_test", target_under_test = ":" + name + "_top", mnemonics = ["CapnpJava", "CapnpJavaSrcjar"], size = "small")
    path_mapped_actions_test(name = name + "_rs_path_mapping_test", target_under_test = ":" + name + "_dashed_rs_generated", mnemonics = ["CapnpRust"], size = "small")
    native.test_suite(name = name, tests = [":" + name + "_closure_test", ":" + name + "_chain_test", ":" + name + "_shared_schema_test", ":" + name + "_external_test", ":" + name + "_dashed_module_test", ":" + name + "_digit_module_test", ":" + name + "_cc_path_mapping_test", ":" + name + "_java_path_mapping_test", ":" + name + "_rs_path_mapping_test"] + standard_tests)
