"""Analysis tests that the Perl toolchains resolved for a platform, xs and distribution do not change."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//tools/testing/conformance:resolution.bzl", "resolution_forward_args", "resolution_suite")

visibility("private")

_TARGET_TYPE = str(Label("//perl:toolchain_type"))
_EXEC_TYPE = str(Label("//perl:exec_toolchain_type"))

_ResolvedInfo = provider(doc = "The Perl toolchains a platform resolves to.", fields = {"exec": "Distribution of the exec toolchain.", "target": "Distribution of the target toolchain."})

def _resolved_impl(ctx):
    return [_ResolvedInfo(
        exec = ctx.toolchains[_EXEC_TYPE].probe.distribution,
        target = ctx.toolchains[_TARGET_TYPE].probe.distribution,
    )]

_resolved = rule(
    implementation = _resolved_impl,
    doc = "Reports the Perl exec and target toolchains resolved for its platform.",
    toolchains = [_EXEC_TYPE, _TARGET_TYPE],
)

_forward = rule(
    doc = "Forwards the Perl toolchains of resolved built for a platform, distribution and xs.",
    **resolution_forward_args(
        _ResolvedInfo,
        flags = {
            "distribution": ("//perl:distribution", attr.string(mandatory = True, doc = "Value of the distribution flag.")),
            "xs": ("//perl:xs", attr.bool(mandatory = True, doc = "Value of the xs flag.")),
        },
        constants = {"//perl/private:probe_flag": True},
    )
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    resolved = analysistest.target_under_test(env)[_ResolvedInfo]
    asserts.equals(env, ctx.attr.want, resolved.exec)
    asserts.equals(env, ctx.attr.want, resolved.target)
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

def _platform_label(platform):
    return "//tools/platforms:" + platform + ("_no_msvc" if platform.startswith("windows") else "")

def perl_resolution_tests(name, size):
    """Declares one test per platform, distribution and xs setting that checks the Perl toolchains it resolves to."""
    resolution_suite(name, _resolved, _forward, _test, [
        {
            "name": want,
            "subject": {
                "distribution": distribution,
                "exec_platform": _platform_label(platform),
                "platform": _platform_label(platform),
                "xs": xs,
            },
            "test": {"want": want},
        }
        for platform, distribution, xs, want in _CASES
    ], size)
