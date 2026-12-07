"""Analysis tests that a musl target resolves the musl GHC and a glibc target the glibc one."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")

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
            "//command_line_option:extra_execution_platforms": [str(Label("//haskell/tests:linux_x86_64_exec"))],
            "//command_line_option:platforms": [str(Label(target))],
        },
    )

_musl_test = _resolution_test("//haskell/tests:linux_x86_64_musl_target")

_glibc_test = _resolution_test("//haskell/tests:linux_x86_64_glibc_target")

def haskell_resolution_tests(name):
    """Declares tests that the generated toolchain package resolves the most specific GHC."""
    _resolved(name = name + "_subject", tags = ["manual"])
    _musl_test(name = name + "_musl", target_under_test = ":" + name + "_subject", suffix = "dx_haskell_toolchains__linux_x86_64_musl/lib")
    _glibc_test(name = name + "_glibc", target_under_test = ":" + name + "_subject", suffix = "dx_haskell_toolchains__linux_x86_64/lib")
