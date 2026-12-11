"""Wrapper conformance tests for C, C++ and Objective-C."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cc//cc/common:objc_info.bzl", "ObjcInfo")
load("//cc/private:defs.bzl", "CC_COVERAGE_INPUTS", "CC_STRICT_WARNINGS", "cc_coverage_features", "cc_coverage_mismatch", "cc_coverage_settings", "cc_coverage_unsupported", "cc_param_file_features")
load("//cc/private/toolchain/launcher:defs.bzl", "launcher_cpus")
load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core:msvc_crt.bzl", "MSVC_CRT_FROM_RUST", "msvc_coverage_copts", "msvc_crt_reset_settings", "msvc_crt_static_settings")
load("//core/private/testing:defs.bzl", "expect_equal")
load("//core/quality:sources.bzl", "QualitySourcesInfo")

_STRICT = CC_STRICT_WARNINGS

_CXX_ONLY = ["old-style-cast", "useless-cast", "overloaded-virtual", "non-virtual-dtor", "suggest-override", "zero-as-null-pointer-constant"]

def _coverage_inputs(features, collect, compiler, compiler_flag):
    return dict(zip(CC_COVERAGE_INPUTS, [features, collect, compiler, compiler_flag]))

def cc_wrapper_contract_tests(name, size = "small"):
    """Instantiates C, C++ and Objective-C wrapper contract tests."""
    dx_wrapper_contract_tests(
        name,
        size = size,
        file_classes = ["c", "cpp", "objc", "objcpp"],
        wrappers = {
            "binary": "//cc/tests/fixtures/hello:hello",
            "library": "//cc/tests/fixtures/hello:hello_lib",
            "test": "//cc/tests/fixtures/hello:hello_test",
        },
        extra_checks = [
            expect_equal("coverage off keeps features", cc_coverage_features(["a"], False), ["a"]),
            expect_equal("coverage on adds llvm maps", cc_coverage_features(["a"], True), ["a", "llvm_coverage_map_format", "-gcc_coverage_map_format"]),
            expect_equal("coverage on is idempotent", cc_coverage_features(["llvm_coverage_map_format"], True), ["llvm_coverage_map_format", "-gcc_coverage_map_format"]),
            expect_equal("coverage opt-out keeps features", cc_coverage_features(["-coverage"], True), ["-coverage"]),
            expect_equal("llvm maps opt-out keeps features", cc_coverage_features(["-llvm_coverage_map_format"], True), ["-llvm_coverage_map_format"]),
            expect_equal("coverage settings keep a coverage opt-out", cc_coverage_settings(_coverage_inputs(["-coverage"], True, "", "")), {"//command_line_option:features": ["-coverage"]}),
            expect_equal("clang keeps llvm maps", cc_coverage_features([], True, "clang"), ["llvm_coverage_map_format", "-gcc_coverage_map_format"]),
            expect_equal("gcc gets no llvm maps", cc_coverage_features(["a"], True, "gcc"), ["a"]),
            expect_equal("msvc gets no llvm maps", cc_coverage_features(["a"], True, "msvc-cl"), ["a"]),
            expect_equal("custom compiler gets no llvm maps", cc_coverage_features(["a"], True, "icx"), ["a"]),
            expect_equal("coverage settings off keep features", cc_coverage_settings(_coverage_inputs(["a"], False, "", "")), {"//command_line_option:features": ["a"]}),
            expect_equal("coverage settings on add llvm maps", cc_coverage_settings(_coverage_inputs([], True, "", "")), {"//command_line_option:features": ["llvm_coverage_map_format", "-gcc_coverage_map_format"]}),
            expect_equal("coverage settings follow the gcc flag", cc_coverage_settings(_coverage_inputs(["a"], True, "", "gcc")), {"//command_line_option:features": ["a"]}),
            expect_equal("llvm coverage supported", cc_coverage_unsupported("clang"), ""),
            expect_equal("unknown compiler not blocked", cc_coverage_unsupported("icx"), ""),
            expect_equal("gcc coverage supported", cc_coverage_unsupported("gcc"), ""),
            expect_equal("gcc with llvm maps names the flag", "--compiler=gcc" in cc_coverage_mismatch("gcc", True), True),
            expect_equal("gcc without llvm maps passes", cc_coverage_mismatch("gcc", False), ""),
            expect_equal("clang with llvm maps passes", cc_coverage_mismatch("clang", True), ""),
            expect_equal("icx with llvm maps passes", cc_coverage_mismatch("icx", True), ""),
            expect_equal("space in srcs drops the params file", cc_param_file_features({}, ["dir with space/a.cc"], None), ["-compiler_param_file"]),
            expect_equal("quote in local_defines drops the params file", cc_param_file_features({"local_defines": ['NAME="x"']}, ["a.cc"], None), ["-compiler_param_file"]),
            expect_equal("plain target keeps the params file", cc_param_file_features({"copts": ["-O2"]}, ["a.cc"], ["a.h"]), []),
            expect_equal("select is not inspected", cc_param_file_features({"copts": select({"//conditions:default": ["-DA B"]})}, ["a.cc"], None), []),
            expect_equal("gcc checks null dereferences", "-Wnull-dereference" in _STRICT["gcc"].both, True),
            expect_equal("gcc C++ checks useless casts and extra semicolons", [f in _STRICT["gcc"].cxx for f in ["-Wuseless-cast", "-Wextra-semi"]], [True, True]),
            expect_equal("mingw-gcc takes the gcc set", _STRICT["mingw-gcc"], _STRICT["gcc"]),
            expect_equal("clang-cl takes the clang set", _STRICT["clang-cl"].both, ["/clang:" + f for f in _STRICT["clang"].both]),
            expect_equal("clang-cl C++ takes the clang C++ set", _STRICT["clang-cl"].cxx, ["/clang:" + f for f in _STRICT["clang"].cxx]),
            expect_equal("clang-cl C takes the clang C set", _STRICT["clang-cl"].c, ["/clang:" + f for f in _STRICT["clang"].c]),
            expect_equal("msvc uses /Wall with conformance and angle-bracket and INCLUDE headers external and quiet", [f in _STRICT["msvc-cl"].both for f in ["/Wall", "/permissive-", "/external:W0", "/external:anglebrackets", "/external:env:INCLUDE"]], [True, True, True, True, True]),
            expect_equal("msvc only turns warnings off with /wd", [f for f in _STRICT["msvc-cl"].both if f.startswith("/w") and not f.startswith("/wd") and f != "/Wall"], []),
            expect_equal("C sets carry no C++-only flag", [f for compiler in _STRICT for f in _STRICT[compiler].both + _STRICT[compiler].c if any([cxx in f for cxx in _CXX_ONLY])], []),
            expect_equal("rust marks the static CRT", msvc_crt_static_settings(["a"]), {"//command_line_option:features": ["a", "-dynamic_link_msvcrt", "static_link_msvcrt"], MSVC_CRT_FROM_RUST: True}),
            expect_equal("cc_binary under rust drops the static CRT", msvc_crt_reset_settings(["a", "-dynamic_link_msvcrt", "static_link_msvcrt"], True), {"//command_line_option:features": ["a"], MSVC_CRT_FROM_RUST: False}),
            expect_equal("cc_binary keeps a command line static CRT", msvc_crt_reset_settings(["static_link_msvcrt"], False), {"//command_line_option:features": ["static_link_msvcrt"], MSVC_CRT_FROM_RUST: False}),
            expect_equal("msvc coverage undefines ISO wide stdio", msvc_coverage_copts(["/O2"], True, True), ["/O2", "/U_CRT_STDIO_ISO_WIDE_SPECIFIERS"]),
            expect_equal("msvc coverage adds the undefine once", msvc_coverage_copts(["/U_CRT_STDIO_ISO_WIDE_SPECIFIERS"], True, True), ["/U_CRT_STDIO_ISO_WIDE_SPECIFIERS"]),
            expect_equal("msvc without coverage keeps ISO wide stdio", msvc_coverage_copts([], True, False), []),
            expect_equal("non-msvc coverage keeps copts", msvc_coverage_copts([], False, True), []),
            expect_equal("a windows x86_64 host builds only the arm64 launcher", launcher_cpus(["@platforms//cpu:x86_64", "@platforms//os:windows"]), ["aarch64"]),
            expect_equal("a windows arm64 host builds only the x86_64 launcher", launcher_cpus(["@platforms//cpu:aarch64", "@platforms//os:windows"]), ["x86_64"]),
            expect_equal("a linux host builds every windows launcher", launcher_cpus(["@platforms//cpu:x86_64", "@platforms//os:linux"]), ["aarch64", "x86_64"]),
            expect_equal("msvc coverage reported", "msvc-cl" in cc_coverage_unsupported("msvc-cl"), True),
        ],
    )

def _macos_coverage_tools_impl(ctx):
    env = analysistest.begin(ctx)
    run_env = analysistest.target_under_test(env)[RunEnvironmentInfo].environment
    for key in ["LLVM_COV", "LLVM_PROFDATA"]:
        value = run_env.get(key, "")
        asserts.true(env, value.endswith(key.lower().replace("_", "-")), key + "=" + value)
        asserts.false(env, "apple_support" in value, key + "=" + value)
        cc_value = run_env.get("DX_CC_" + key, "")
        asserts.true(env, cc_value.endswith(key.lower().replace("_", "-")), "DX_CC_" + key + "=" + cc_value)
    return analysistest.end(env)

_macos_coverage_tools_test = analysistest.make(
    _macos_coverage_tools_impl,
    config_settings = {"//command_line_option:collect_code_coverage": True},
)

def cc_macos_coverage_tools_test(name, target, size):
    """Asserts a cc_test on macOS collects coverage with the hermetic llvm tools and passes the cc toolchain's tools."""
    _macos_coverage_tools_test(
        name = name,
        size = size,
        target_under_test = target,
        target_compatible_with = ["@platforms//os:macos"],
    )

def _gcc_asan_env_impl(ctx):
    env = analysistest.begin(ctx)
    run_env = analysistest.target_under_test(env)[RunEnvironmentInfo].environment
    if ctx.attr.expect:
        asserts.equals(env, ctx.attr.expect, run_env.get("ASAN_OPTIONS"))
    else:
        asserts.false(env, "ASAN_OPTIONS" in run_env, "ASAN_OPTIONS set without GCC")
    return analysistest.end(env)

_gcc_asan_env_gcc_test = analysistest.make(
    _gcc_asan_env_impl,
    attrs = {"expect": attr.string()},
    config_settings = {str(Label("//cc:compiler")): "gcc"},
)

_gcc_asan_env_llvm_test = analysistest.make(
    _gcc_asan_env_impl,
    attrs = {"expect": attr.string()},
    config_settings = {str(Label("//cc:compiler")): "llvm"},
)

def cc_gcc_asan_env_tests(name, target, expect, expect_llvm = "", **kwargs):
    """Asserts cc_test sets ASAN_OPTIONS to expect under GCC and to expect_llvm (default unset) under LLVM."""
    _gcc_asan_env_gcc_test(name = name + "_gcc", size = "small", expect = expect, target_under_test = target, **kwargs)
    _gcc_asan_env_llvm_test(name = name + "_llvm", size = "small", expect = expect_llvm, target_under_test = target, **kwargs)
    native.test_suite(name = name, tests = [name + "_gcc", name + "_llvm"], **kwargs)

def _external_toolchain_asan_test(toolchain):
    return analysistest.make(
        _gcc_asan_env_impl,
        attrs = {"expect": attr.string()},
        config_settings = {
            "//command_line_option:collect_code_coverage": False,
            "//command_line_option:extra_toolchains": [toolchain],
        },
    )

_asan_env_external_gcc_test = _external_toolchain_asan_test(str(Label("//cc/tests/fixtures/external_toolchain:gcc_toolchain")))
_asan_env_external_icx_test = _external_toolchain_asan_test(str(Label("//cc/tests/fixtures/external_toolchain:icx_toolchain")))

def cc_external_asan_env_tests(name, target, **kwargs):
    """Asserts cc_test sets ASAN_OPTIONS under an external GCC toolchain and not under another external compiler."""
    _asan_env_external_gcc_test(name = name + "_gcc", size = "small", expect = "verify_asan_link_order=0", target_under_test = target, **kwargs)
    _asan_env_external_icx_test(name = name + "_icx", size = "small", target_under_test = target, **kwargs)
    native.test_suite(name = name, tests = [name + "_gcc", name + "_icx"], **kwargs)

def _coverage_mismatch_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, "--compiler=gcc")
    return analysistest.end(env)

def _icx_coverage_impl(ctx):
    env = analysistest.begin(ctx)
    return analysistest.end(env) + [coverage_common.instrumented_files_info(ctx)]

def _coverage_flag_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, "does not ship gcov")
    return analysistest.end(env)

def _external_coverage_test(toolchain, impl, **settings):
    return analysistest.make(
        impl,
        expect_failure = impl != _icx_coverage_impl,
        config_settings = {
            "//command_line_option:collect_code_coverage": True,
            "//command_line_option:extra_toolchains": [toolchain],
        } | settings,
    )

_coverage_external_gcc_test = _external_coverage_test(str(Label("//cc/tests/fixtures/external_toolchain:gcc_toolchain")), _coverage_mismatch_impl, **{"//command_line_option:features": []})
_coverage_external_gcc_flag_test = _external_coverage_test(str(Label("//cc/tests/fixtures/external_toolchain:gcc_toolchain")), _coverage_flag_impl, **{"//command_line_option:compiler": "gcc"})
_coverage_external_icx_test = _external_coverage_test(str(Label("//cc/tests/fixtures/external_toolchain:icx_toolchain")), _icx_coverage_impl)

def cc_external_coverage_tests(name, target, **kwargs):
    """Asserts cc_test coverage fails fast under an external GCC toolchain without --compiler."""
    _coverage_external_gcc_test(name = name + "_gcc", size = "small", target_under_test = target, **kwargs)
    _coverage_external_gcc_flag_test(name = name + "_gcc_flag", size = "small", target_under_test = target, **kwargs)
    _coverage_external_icx_test(name = name + "_icx", size = "small", target_under_test = target, **kwargs)
    native.test_suite(name = name, tests = [name + "_gcc", name + "_gcc_flag", name + "_icx"], **kwargs)

def _objc_library_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.true(env, ObjcInfo in target, "objc_library lost ObjcInfo")
    asserts.true(env, CcInfo in target, "objc_library lost CcInfo")
    asserts.false(env, QualitySourcesInfo in target, "objc_library must be the upstream rule, not a forwarder")
    return analysistest.end(env)

_objc_library_test = analysistest.make(_objc_library_impl)

def objc_library_tests(name, target, **kwargs):
    """Asserts objc_library is the plain upstream rule: ObjcInfo and CcInfo, no forwarder provider."""
    _objc_library_test(name = name, target_under_test = target, **kwargs)

def _objc_werror_impl(expected):
    def impl(ctx):
        env = analysistest.begin(ctx)
        compiles = [a for a in analysistest.target_actions(env) if a.mnemonic in ("ObjcCompile", "CppCompile")]
        asserts.true(env, len(compiles) > 0, "no objc compile actions")
        for action in compiles:
            asserts.equals(env, expected, "-Werror" in action.argv, "compile argv: " + " ".join(action.argv))
        return analysistest.end(env)

    return impl

_objc_werror_on_test = analysistest.make(_objc_werror_impl(True))
_objc_werror_off_test = analysistest.make(
    _objc_werror_impl(False),
    config_settings = {str(Label("//config:warnings_as_errors")): False},
)

def objc_warnings_tests(name, target, **kwargs):
    """Asserts cc_objc_library compiles with -Werror, and without it under --@rules_dx//config:warnings_as_errors=false."""
    _objc_werror_on_test(name = name + "_on", target_under_test = target, **kwargs)
    _objc_werror_off_test(name = name + "_off", target_under_test = target, **kwargs)
    native.test_suite(name = name, tests = [name + "_on", name + "_off"])

def _build_id_impl(ctx):
    env = analysistest.begin(ctx)
    links = [a for a in analysistest.target_actions(env) if a.mnemonic == "CppLink"]
    asserts.equals(env, 1, len(links))
    asserts.true(env, "-Wl,--build-id=sha1" in links[0].argv, "link argv: " + " ".join(links[0].argv))
    return analysistest.end(env)

_build_id_test = analysistest.make(_build_id_impl)

def cc_build_id_test(name, target):
    """Asserts a cc_binary link action asks for a sha1 build-id on Linux."""
    _build_id_test(
        name = name,
        size = "small",
        target_under_test = target,
        target_compatible_with = ["@platforms//os:linux"],
    )

_RuleFeaturesInfo = provider(doc = "The features set on a rule.", fields = {"features": "The rule's features attribute."})

def _rule_features_aspect_impl(_target, ctx):
    return [_RuleFeaturesInfo(features = ctx.rule.attr.features)]

_rule_features_aspect = aspect(implementation = _rule_features_aspect_impl)

def _param_file_impl(ctx):
    env = analysistest.begin(ctx)
    features = analysistest.target_under_test(env)[_RuleFeaturesInfo].features
    asserts.true(env, "-compiler_param_file" in features, "spaced copts drop the params file: " + " ".join(features))
    return analysistest.end(env)

_param_file_test = analysistest.make(_param_file_impl, extra_target_under_test_aspects = [_rule_features_aspect])

def cc_param_file_test(name, target):
    """Asserts a cc_library with a spaced copt compiles from an inline command line, not a params file."""
    _param_file_test(name = name, size = "small", target_under_test = target)

def _static_link_impl(ctx):
    env = analysistest.begin(ctx)
    links = [a for a in analysistest.target_actions(env) if a.mnemonic == "CppLink"]
    asserts.equals(env, 1, len(links))
    dylibs = [f.path for f in links[0].inputs.to_list() if f.path.endswith(tuple(ctx.attr.suffixes))]
    asserts.equals(env, [], dylibs)
    return analysistest.end(env)

_static_link_test = analysistest.make(_static_link_impl, attrs = {"suffixes": attr.string_list()})

def cc_macos_static_link_test(name, target):
    """Asserts a cc_test link on macOS takes no dynamic library inputs."""
    _static_link_test(
        name = name,
        size = "small",
        target_under_test = target,
        suffixes = [".dylib"],
        target_compatible_with = ["@platforms//os:macos"],
    )

def cc_windows_static_link_test(name, target):
    """Asserts a cc_test link on Windows takes no DLL import library inputs."""
    _static_link_test(
        name = name,
        size = "small",
        target_under_test = target,
        suffixes = [".if.lib"],
        target_compatible_with = ["@platforms//os:windows"],
    )

def _no_link_impl(ctx):
    env = analysistest.begin(ctx)
    links = [a.mnemonic for a in analysistest.target_actions(env) if a.mnemonic == "CppLink"]
    asserts.equals(env, [], links)
    return analysistest.end(env)

_no_link_test = analysistest.make(_no_link_impl)

def cc_macos_no_dylib_test(name, target):
    """Asserts a cc_library on macOS has no link action, so it builds no dylib."""
    _no_link_test(
        name = name,
        size = "small",
        target_under_test = target,
        target_compatible_with = ["@platforms//os:macos"],
    )
