"""Analysis tests for the Swift wrappers."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_swift//swift:providers.bzl", "SwiftInfo")
load("//core:msvc_crt.bzl", "MSVC_CRT_FROM_RUST", "MSVC_STATIC_CRT")
load("//swift/private:providers.bzl", "SwiftDocsInfo")

def _library_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.true(env, SwiftInfo in target)
    asserts.true(env, CcInfo in target)
    asserts.true(env, DefaultInfo in target)
    asserts.true(env, SwiftDocsInfo in target)
    asserts.equals(env, 1, len(target[SwiftDocsInfo].graphs))
    asserts.equals(env, ctx.attr.srcs, [f.basename for f in target[SwiftDocsInfo].srcs])
    return analysistest.end(env)

def _binary_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.true(env, DefaultInfo in target)
    asserts.true(env, target[DefaultInfo].files_to_run.executable != None)
    return analysistest.end(env)

swift_library_provider_test = analysistest.make(
    _library_impl,
    attrs = {"srcs": attr.string_list(default = ["greet.swift"], doc = "Basenames of the sources the docs provider must carry.")},
)
swift_binary_provider_test = analysistest.make(_binary_impl)

_LinkLibInfo = provider(doc = "LIB values of the CppLink actions under a target.", fields = {"libs": "Depset of LIB strings."})

def _link_lib_aspect_impl(target, ctx):
    upstream = getattr(ctx.rule.attr, "upstream", None)
    deps = upstream if type(upstream) == "list" else ([upstream] if upstream != None else [])
    libs = [action.env.get("LIB", "") for action in target.actions if action.mnemonic == "CppLink" and action.env != None]
    return [_LinkLibInfo(libs = depset(libs, transitive = [d[_LinkLibInfo].libs for d in deps if _LinkLibInfo in d]))]

_link_lib_aspect = aspect(implementation = _link_lib_aspect_impl, attr_aspects = ["upstream"])

def _dynamic_crt_impl(ctx):
    env = analysistest.begin(ctx)
    libs = analysistest.target_under_test(env)[_LinkLibInfo].libs.to_list()
    asserts.true(env, len(libs) > 0, "no CppLink action with a LIB")
    for lib in libs:
        asserts.true(env, "/dynamic" in lib, "LIB=" + lib)
        asserts.false(env, "/static" in lib, "LIB=" + lib)
    return analysistest.end(env)

swift_binary_dynamic_crt_test = analysistest.make(
    _dynamic_crt_impl,
    extra_target_under_test_aspects = [_link_lib_aspect],
    config_settings = {
        "//command_line_option:features": MSVC_STATIC_CRT,
        str(Label(MSVC_CRT_FROM_RUST)): True,
    },
)

def _coverage_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    run_env = target[RunEnvironmentInfo].environment
    script = run_env.get("CC_CODE_COVERAGE_SCRIPT", "")
    asserts.true(env, script.removesuffix(".exe").endswith("/tools/coverage/collect/collect_native"), "CC_CODE_COVERAGE_SCRIPT=" + script)
    paths = [f.path for f in target[DefaultInfo].default_runfiles.files.to_list()]
    for key, tool in [("LLVM_COV", "llvm-cov"), ("LLVM_PROFDATA", "llvm-profdata")]:
        value = run_env.get(key, "")
        if ctx.attr.tools_from:
            asserts.true(env, ctx.attr.tools_from in value, key + " is not from " + ctx.attr.tools_from + ": " + value)
        else:
            asserts.true(env, value.removesuffix(".exe").endswith(tool), key + "=" + value)
        if value.endswith("_macos"):
            asserts.true(env, value + ".launch" in paths, key + " launch descriptor is not in the test runfiles: " + value + ".launch")
    asserts.equals(env, "test_binary", run_env.get("DX_COVERAGE_CLANG_OBJECTS"))
    return analysistest.end(env)

_coverage_test = analysistest.make(
    _coverage_impl,
    attrs = {"tools_from": attr.string(doc = "A substring the coverage tool paths must contain.")},
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:experimental_generate_llvm_lcov": True,
    },
)

def swift_test_coverage_test(name, target_under_test, **kwargs):
    """Asserts a swift_test hands the Swift toolchain llvm-cov and llvm-profdata to the coverage collector."""
    _coverage_test(
        name = name,
        size = "small",
        target_under_test = target_under_test,
        tools_from = select({
            "@platforms//os:linux": "dx_swift",
            "@platforms//os:macos": "_macos",
            "@platforms//os:windows": "dx_swift_windows",
            "//conditions:default": "",
        }),
        **kwargs
    )

def _warnings_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic == "SwiftCompile"]
    asserts.true(env, len(actions) > 0, "no SwiftCompile action")
    for action in actions:
        asserts.equals(env, ctx.attr.expect, "-warnings-as-errors" in action.argv, "SwiftCompile argv: " + " ".join(action.argv))
    return analysistest.end(env)

_warnings_on_test = analysistest.make(
    _warnings_impl,
    attrs = {"expect": attr.bool(default = True)},
    config_settings = {str(Label("//config:warnings_as_errors")): True},
)

_warnings_off_test = analysistest.make(
    _warnings_impl,
    attrs = {"expect": attr.bool(default = False)},
    config_settings = {str(Label("//config:warnings_as_errors")): False},
)

def swift_warnings_as_errors_tests(name, target_under_test, **kwargs):
    """Asserts the SwiftCompile action passes -warnings-as-errors when the flag is true."""
    _warnings_on_test(name = name + "_on", size = "small", target_under_test = target_under_test, **kwargs)
    _warnings_off_test(name = name + "_off", size = "small", target_under_test = target_under_test, **kwargs)
    native.test_suite(name = name, tests = [name + "_on", name + "_off"], **kwargs)

def _strict_concurrency_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic == "SwiftCompile"]
    asserts.true(env, len(actions) > 0, "no SwiftCompile action")
    for action in actions:
        asserts.true(env, "-strict-concurrency=complete" in action.argv, "SwiftCompile argv: " + " ".join(action.argv))
    return analysistest.end(env)

_strict_concurrency_test = analysistest.make(_strict_concurrency_impl)

def swift_strict_concurrency_test(name, target_under_test, **kwargs):
    """Asserts the SwiftCompile action passes -strict-concurrency=complete."""
    _strict_concurrency_test(name = name, size = "small", target_under_test = target_under_test, **kwargs)

def _index_store_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic == "SwiftCompile"]
    asserts.true(env, len(actions) > 0, "no SwiftCompile action")
    stores = [f.path for a in actions for f in a.outputs.to_list() if f.path.endswith(".indexstore")]
    asserts.equals(env, ctx.attr.expect, len(stores) > 0, "index stores: {}".format(stores))
    return analysistest.end(env)

_index_store_default_test = analysistest.make(
    _index_store_impl,
    attrs = {"expect": attr.bool(default = False)},
)

_index_store_opt_in_test = analysistest.make(
    _index_store_impl,
    attrs = {"expect": attr.bool(default = True)},
    config_settings = {"//command_line_option:features": ["swift.index_while_building"]},
)

def swift_index_store_tests(name, target_under_test, size = "small", **kwargs):
    """Asserts SwiftCompile writes an index store only when a build turns on swift.index_while_building."""
    _index_store_default_test(name = name + "_default", size = size, target_under_test = target_under_test, **kwargs)
    _index_store_opt_in_test(name = name + "_opt_in", size = size, target_under_test = target_under_test, **kwargs)
    native.test_suite(name = name, tests = [name + "_default", name + "_opt_in"], **kwargs)
