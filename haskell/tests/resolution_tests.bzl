"""Analysis tests that Haskell targets resolve the right GHC and the mingw C toolchain only on Windows."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//haskell/private/toolchain:transition.bzl", "GHC_MINGW_ATTRS", "ghc_mingw_on_windows", "ghc_mingw_transition")

visibility("private")

_TYPE = str(Label("//haskell:toolchain_type"))

_ResolvedInfo = provider(doc = "The libdir of the resolved GHC toolchain.", fields = ["toolchain"])

def _resolved_impl(ctx):
    return [DefaultInfo(files = depset(), runfiles = ctx.runfiles()), _ResolvedInfo(toolchain = ctx.toolchains[_TYPE].libdir_path)]

_resolved = rule(
    implementation = _resolved_impl,
    toolchains = [_TYPE],
)

def _resolution_test_impl(ctx):
    env = analysistest.begin(ctx)
    toolchain = analysistest.target_under_test(env)[_ResolvedInfo].toolchain
    asserts.true(env, toolchain.endswith(ctx.attr.suffix), "resolved %s, want a libdir ending in %s" % (toolchain, ctx.attr.suffix))
    return analysistest.end(env)

def _resolution_test(target):
    return platform_analysistest(
        _resolution_test_impl,
        attrs = {"suffix": attr.string()},
        config_settings = {
            "//command_line_option:compilation_mode": "fastbuild",
            "//command_line_option:platforms": [str(Label(target))],
        },
        cross_tests = True,
    )

_musl_test = _resolution_test("//tools/platforms:linux_x86_64_musl")

_glibc_test = _resolution_test("//tools/platforms:linux_x86_64")

def haskell_resolution_tests(name):
    """Declares tests that the generated toolchain package resolves the most specific GHC; the musl one runs under --//config:cross_tests only."""
    _resolved(name = name + "_subject", tags = ["manual"])
    _musl_test(name = name + "_musl", target_compatible_with = cross_tests_compatible_with(), target_under_test = ":" + name + "_subject", suffix = "dx_haskell_toolchains__linux_x86_64_musl/lib")
    _glibc_test(name = name + "_glibc", target_compatible_with = cross_tests_compatible_with("linux_x86_64"), target_under_test = ":" + name + "_subject", suffix = "dx_haskell_toolchains__linux_x86_64/lib")

_MingwInfo = provider(doc = "The ghc_mingw value a dep was configured with.", fields = ["value"])

def _mingw_flag_impl(ctx):
    return [_MingwInfo(value = ctx.attr._flag[BuildSettingInfo].value)]

_mingw_flag = rule(
    implementation = _mingw_flag_impl,
    attrs = {"_flag": attr.label(default = Label("//haskell/private/toolchain:ghc_mingw"))},
)

def _mingw_probe_impl(ctx):
    return [ctx.attr.dep[0][_MingwInfo]]

_mingw_probe = rule(
    implementation = _mingw_probe_impl,
    attrs = GHC_MINGW_ATTRS | {"dep": attr.label(cfg = ghc_mingw_transition, providers = [_MingwInfo])},
)

def _mingw_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.want, analysistest.target_under_test(env)[_MingwInfo].value)
    return analysistest.end(env)

def _mingw_test(target):
    return platform_analysistest(
        _mingw_test_impl,
        attrs = {"want": attr.bool()},
        config_settings = {"//command_line_option:platforms": [str(Label(target))]},
    )

_mingw_linux_test = _mingw_test("//tools/platforms:linux_x86_64")

_mingw_windows_test = _mingw_test("//tools/platforms:windows_x86_64")

def haskell_mingw_tests(name):
    """Declares tests that the mingw transition sets ghc_mingw on Windows targets only."""
    _mingw_flag(name = name + "_flag", tags = ["manual"])
    _mingw_probe(name = name + "_subject", dep = ":" + name + "_flag", ghc_mingw = ghc_mingw_on_windows(), tags = ["manual"])
    _mingw_linux_test(name = name + "_linux", size = "small", target_under_test = ":" + name + "_subject", want = False)
    _mingw_windows_test(name = name + "_windows", size = "small", target_under_test = ":" + name + "_subject", want = True)
