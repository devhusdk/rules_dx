"""Analysis tests that the D toolchain resolved for an exec and target platform does not change."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//tools/testing/conformance:resolution.bzl", "resolution_forward_args", "resolution_suite")

visibility("private")

_TYPE = str(Label("//d:toolchain_type"))

_ResolvedInfo = provider(doc = "The compiler and runtime a platform pair resolves to.", fields = {"compiler": "Label of the compiler.", "druntime": "Label of the runtime."})

def _resolved_impl(ctx):
    info = ctx.toolchains[_TYPE].d_toolchain_info
    return [_ResolvedInfo(compiler = str(info.d_compiler.label), druntime = str(info.druntime.label))]

_resolved = rule(
    implementation = _resolved_impl,
    doc = "Reports the D toolchain resolved for its exec and target platform.",
    toolchains = [_TYPE],
)

_forward = rule(
    doc = "Forwards the resolved toolchains built for an exec and target platform.",
    **resolution_forward_args(_ResolvedInfo)
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    resolved = analysistest.target_under_test(env)[_ResolvedInfo]
    asserts.equals(env, str(Label("@dx_d_toolchains__" + ctx.attr.exec_cell + "//:dmd")), resolved.compiler)
    asserts.equals(env, str(Label("@dx_d_toolchains__" + ctx.attr.target_cell + "//:druntime")), resolved.druntime)
    return analysistest.end(env)

_test = analysistest.make(_test_impl, attrs = {
    "exec_cell": attr.string(mandatory = True, doc = "Cell whose compiler runs on the exec platform."),
    "target_cell": attr.string(mandatory = True, doc = "Cell whose runtime the target links."),
})

_CASES = [
    ("linux_arm64", "linux_arm64"),
    ("linux_x86_64", "linux_x86_64"),
    ("macos_arm64", "macos_arm64"),
    ("windows_arm64", "windows_arm64"),
    ("windows_x86_64", "windows_x86_64"),
    ("linux_arm64", "linux_x86_64"),
    ("linux_x86_64", "linux_arm64"),
    ("macos_arm64", "linux_arm64"),
    ("windows_arm64", "windows_x86_64"),
    ("windows_x86_64", "windows_arm64"),
]

def d_resolution_tests(name, size):
    """Declares one test per D exec and target cell that checks the toolchain it resolves to; only the host cell runs without --//config:cross_tests."""
    resolution_suite(name, _resolved, _forward, _test, [
        {
            "name": exec_platform if exec_platform == platform else exec_platform + "_to_" + platform,
            "subject": {"exec_platform": "//tools/platforms:" + exec_platform, "platform": "//tools/platforms:" + platform},
            "test": {"exec_cell": exec_platform, "target_cell": platform},
            "compatible_with": cross_tests_compatible_with(exec_platform if exec_platform == platform else None),
        }
        for exec_platform, platform in _CASES
    ], size)
