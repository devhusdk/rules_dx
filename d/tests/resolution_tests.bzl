"""Analysis tests that the D toolchain resolved for an exec and target platform does not change."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

_TYPE = str(Label("//d:toolchain_type"))

_ResolvedInfo = provider(doc = "The compiler and runtime a platform pair resolves to.", fields = {"compiler": "Label of the compiler.", "druntime": "Label of the runtime."})

_PairInfo = provider(doc = "The platform targets a case depends on.", fields = {"exec": "Label of the exec platform.", "target": "Label of the target platform."})

def _resolved_impl(ctx):
    info = ctx.toolchains[_TYPE].d_toolchain_info
    return [_ResolvedInfo(compiler = str(info.d_compiler.label), druntime = str(info.druntime.label))]

_resolved = rule(
    implementation = _resolved_impl,
    doc = "Reports the D toolchain resolved for its exec and target platform.",
    toolchains = [_TYPE],
)

def _at_pair_impl(_settings, attr):
    return {
        "//command_line_option:extra_execution_platforms": [attr.exec_platform],
        "//command_line_option:platforms": [attr.platform],
        str(Label("//config:toolchains")): True,
    }

_at_pair_transition = transition(
    implementation = _at_pair_impl,
    inputs = [],
    outputs = [
        "//command_line_option:extra_execution_platforms",
        "//command_line_option:platforms",
        str(Label("//config:toolchains")),
    ],
)

def _forward_impl(ctx):
    return [ctx.attr.resolved[0][_ResolvedInfo], _PairInfo(exec = ctx.attr.exec_platform.label, target = ctx.attr.platform.label)]

_forward = rule(
    implementation = _forward_impl,
    doc = "Forwards the D toolchain of resolved built for an exec and target platform.",
    attrs = {
        "exec_platform": attr.label(providers = [platform_common.PlatformInfo], mandatory = True, doc = "Label of the execution platform."),
        "platform": attr.label(providers = [platform_common.PlatformInfo], mandatory = True, doc = "Label of the target platform."),
        "resolved": attr.label(cfg = _at_pair_transition, providers = [_ResolvedInfo], mandatory = True, doc = "The resolved rule."),
        "_allowlist_function_transition": attr.label(default = Label("@bazel_tools//tools/allowlists/function_transition_allowlist")),
    },
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    resolved = analysistest.target_under_test(env)[_ResolvedInfo]
    pair = analysistest.target_under_test(env)[_PairInfo]
    asserts.equals(env, Label("//tools/platforms:" + ctx.attr.exec_cell), pair.exec)
    asserts.equals(env, Label("//tools/platforms:" + ctx.attr.target_cell), pair.target)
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
    """Declares one test per D exec and target cell that checks the toolchain it resolves to.

    Args:
      name: Prefix of the declared targets and name of the test suite.
      size: Size of each test.
    """
    _resolved(name = name + "_resolved", tags = ["manual"])
    tests = []
    for exec_platform, platform in _CASES:
        cell = exec_platform if exec_platform == platform else exec_platform + "_to_" + platform
        case = name + "_" + cell
        _forward(
            name = case + "_subject",
            exec_platform = "//tools/platforms:" + exec_platform,
            platform = "//tools/platforms:" + platform,
            resolved = ":" + name + "_resolved",
            tags = ["manual"],
            testonly = True,
        )
        _test(name = case + "_test", size = size, exec_cell = exec_platform, target_cell = platform, target_under_test = ":" + case + "_subject")
        tests.append(":" + case + "_test")
    native.test_suite(name = name, tests = tests)
