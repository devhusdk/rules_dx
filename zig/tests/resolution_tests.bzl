"""Analysis tests that the Zig target toolchain resolved for a platform and ABI does not change."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/modules:platforms.bzl", "PLATFORMS")

_TARGET_TYPE = str(Label("//zig:target_toolchain_type"))

ResolvedInfo = provider(doc = "The Zig target a platform resolves to.", fields = {"target": "The zig -target string."})

def _resolved_impl(ctx):
    return [ResolvedInfo(target = ctx.toolchains[_TARGET_TYPE].zigtargetinfo.target)]

_resolved = rule(
    implementation = _resolved_impl,
    doc = "Reports the Zig target of the target toolchain resolved for its platform.",
    toolchains = [_TARGET_TYPE],
)

def _at_platform_impl(_settings, attr):
    return {
        "//command_line_option:platforms": [attr.platform],
        str(Label("//config:toolchains")): True,
    }

_at_platform_transition = transition(
    implementation = _at_platform_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms", str(Label("//config:toolchains"))],
)

def _forward_impl(ctx):
    return [ctx.attr.resolved[0][ResolvedInfo]]

_forward = rule(
    implementation = _forward_impl,
    doc = "Forwards the resolved Zig target of resolved built for platform.",
    attrs = {
        "platform": attr.label(providers = [platform_common.PlatformInfo], mandatory = True, doc = "Label of the target platform."),
        "resolved": attr.label(cfg = _at_platform_transition, providers = [ResolvedInfo], mandatory = True, doc = "The resolved rule."),
        "_allowlist_function_transition": attr.label(default = Label("@bazel_tools//tools/allowlists/function_transition_allowlist")),
    },
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.want, analysistest.target_under_test(env)[ResolvedInfo].target)
    return analysistest.end(env)

_test = analysistest.make(_test_impl, attrs = {"want": attr.string(mandatory = True)})

_CASES = [
    ("linux_x86_64", "", "x86_64-linux-gnu.2.17"),
    ("linux_x86_64", "gnu", "x86_64-linux-gnu.2.17"),
    ("linux_x86_64", "musl", "x86_64-linux-musl"),
    ("linux_x86_64", "none", "x86_64-linux-none"),
    ("linux_arm64", "", "aarch64-linux-gnu.2.17"),
    ("linux_arm64", "musl", "aarch64-linux-musl"),
    ("macos_arm64", "", "aarch64-macos-none"),
    ("macos_arm64", "none", "aarch64-macos-none"),
    ("windows_x86_64", "", "x86_64-windows-gnu"),
    ("windows_x86_64", "gnu", "x86_64-windows-gnu"),
    ("windows_x86_64", "none", "x86_64-windows-none"),
]

def zig_resolution_tests(name, size):
    """Declares one test per platform and ABI that checks the Zig target toolchain it resolves to."""
    _resolved(name = name + "_resolved", tags = ["manual"])
    tests = []
    for platform, abi, want in _CASES:
        case = "{}_{}_{}".format(name, platform, abi or "default")
        label = "//tools/platforms:" + platform + ("_no_msvc" if platform.startswith("windows") else "")
        if abi:
            # An abi constraint makes a distinct constraint set, so it keeps its own platform.
            native.platform(name = case + "_platform", constraint_values = PLATFORMS[platform]["constraints"] + ["//zig:abi_" + abi])
            label = ":" + case + "_platform"
        _forward(
            name = case + "_subject",
            platform = label,
            resolved = ":" + name + "_resolved",
            tags = ["manual"],
            testonly = True,
        )
        _test(name = case + "_test", size = size, target_under_test = ":" + case + "_subject", want = want)
        tests.append(":" + case + "_test")
    native.test_suite(name = name, tests = tests)
