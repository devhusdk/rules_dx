"""Analysis tests that the Perl toolchains resolved for a platform, xs and distribution do not change."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/modules:platforms.bzl", "PLATFORMS")

_TARGET_TYPE = str(Label("//perl:toolchain_type"))
_EXEC_TYPE = str(Label("//perl:exec_toolchain_type"))

_ResolvedInfo = provider(doc = "The Perl toolchains a platform resolves to.", fields = {"exec": "Interpreter path of the exec toolchain.", "target": "Interpreter path of the target toolchain."})

def _resolved_impl(ctx):
    return [_ResolvedInfo(
        exec = ctx.toolchains[_EXEC_TYPE].perl_runtime.interpreter.path,
        target = ctx.toolchains[_TARGET_TYPE].perl_runtime.interpreter.path,
    )]

_resolved = rule(
    implementation = _resolved_impl,
    doc = "Reports the Perl exec and target toolchains resolved for its platform.",
    toolchains = [_EXEC_TYPE, _TARGET_TYPE],
)

def _at_platform_impl(_settings, attr):
    return {
        "//command_line_option:extra_execution_platforms": [attr.platform],
        "//command_line_option:platforms": [attr.platform],
        str(Label("//config:toolchains")): True,
        str(Label("//perl:distribution")): attr.distribution,
        str(Label("//perl:xs")): attr.xs,
    }

_at_platform_transition = transition(
    implementation = _at_platform_impl,
    inputs = [],
    outputs = [
        "//command_line_option:extra_execution_platforms",
        "//command_line_option:platforms",
        str(Label("//config:toolchains")),
        str(Label("//perl:distribution")),
        str(Label("//perl:xs")),
    ],
)

def _forward_impl(ctx):
    return [ctx.attr.resolved[0][_ResolvedInfo]]

_forward = rule(
    implementation = _forward_impl,
    doc = "Forwards the Perl toolchains of resolved built for a platform, distribution and xs.",
    attrs = {
        "distribution": attr.string(mandatory = True, doc = "Value of the distribution flag."),
        "platform": attr.string(mandatory = True, doc = "Label of the target and execution platform."),
        "resolved": attr.label(cfg = _at_platform_transition, providers = [_ResolvedInfo], mandatory = True, doc = "The resolved rule."),
        "xs": attr.bool(mandatory = True, doc = "Value of the xs flag."),
        "_allowlist_function_transition": attr.label(default = Label("@bazel_tools//tools/allowlists/function_transition_allowlist")),
    },
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    resolved = analysistest.target_under_test(env)[_ResolvedInfo]
    want = "/+perl_repositories+perl_" + ctx.attr.want + "/"
    asserts.true(env, want in resolved.exec, "exec " + resolved.exec + " is not in " + want)
    asserts.true(env, want in resolved.target, "target " + resolved.target + " is not in " + want)
    return analysistest.end(env)

_test = analysistest.make(_test_impl, attrs = {"want": attr.string(mandatory = True)})

_CASES = [
    ("linux_x86_64", "perl", False, "x86_64_linux_musl_static"),
    ("linux_x86_64", "perl", True, "x86_64_linux_gnu"),
    ("linux_arm64", "perl", False, "aarch64_linux_musl_static"),
    ("linux_arm64", "perl", True, "aarch64_linux_gnu"),
    ("macos_arm64", "perl", False, "aarch64_macos"),
    ("macos_x86_64", "perl", False, "x86_64_macos"),
    ("windows_x86_64", "perl", False, "x86_64_windows_msvc"),
    ("windows_x86_64", "strawberry", False, "x86_64_windows_strawberry"),
    ("windows_arm64", "perl", False, "aarch64_windows_msvc"),
]

def perl_resolution_tests(name, size):
    """Declares one test per platform, distribution and xs setting that checks the Perl toolchains it resolves to.

    Args:
      name: Prefix of the declared targets and name of the test suite.
      size: Size of each test.
    """
    _resolved(name = name + "_resolved", tags = ["manual"])
    tests = []
    for platform, distribution, xs, want in _CASES:
        case = "{}_{}".format(name, want)
        native.platform(name = case + "_platform", constraint_values = PLATFORMS[platform]["constraints"])
        _forward(
            name = case + "_subject",
            distribution = distribution,
            platform = str(native.package_relative_label(":" + case + "_platform")),
            resolved = ":" + name + "_resolved",
            tags = ["manual"],
            testonly = True,
            xs = xs,
        )
        _test(name = case + "_test", size = size, target_under_test = ":" + case + "_subject", want = want)
        tests.append(":" + case + "_test")
    native.test_suite(name = name, tests = tests)
