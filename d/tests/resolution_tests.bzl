"""Analysis tests that the D toolchain resolved for an exec and target platform does not change."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//tools/testing/conformance:resolution.bzl", "resolution_forward_args", "resolution_suite")

visibility("private")

_TYPE = str(Label("//d:toolchain_type"))

_ResolvedInfo = provider(doc = "The toolchain a platform pair resolves to.", fields = {"cell": "Cell of the toolchain."})

def _resolved_impl(ctx):
    return [_ResolvedInfo(cell = ctx.toolchains[_TYPE].probe)]

_resolved = rule(
    implementation = _resolved_impl,
    doc = "Reports the D toolchain resolved for its exec and target platform.",
    toolchains = [_TYPE],
)

_forward = rule(
    doc = "Forwards the resolved toolchains built for an exec and target platform.",
    **resolution_forward_args(_ResolvedInfo, constants = {"//d/private:probe_flag": True}),
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.want, analysistest.target_under_test(env)[_ResolvedInfo].cell)
    return analysistest.end(env)

_test = analysistest.make(_test_impl, attrs = {"want": attr.string(mandatory = True, doc = "Cell the platform pair must resolve to.")})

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

def _cell(exec_platform, platform):
    return exec_platform if exec_platform == platform else exec_platform + "_to_" + platform

def d_resolution_tests(name, size):
    """Declares one test per D exec and target platform that checks the cell its toolchain comes from."""
    resolution_suite(name, _resolved, _forward, _test, [
        {
            "name": _cell(exec_platform, platform),
            "subject": {"exec_platform": "//tools/platforms:" + exec_platform, "platform": "//tools/platforms:" + platform},
            "test": {"want": _cell(exec_platform, platform)},
        }
        for exec_platform, platform in _CASES
    ], size)
