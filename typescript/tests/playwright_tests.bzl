"""Analysis tests for the platforms typescript_playwright_test accepts."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@dx_pins_data//:dx_playwright.bzl", "DATA")
load("//core:cells.bzl", "unsupported")
load("//core/modules:platforms.bzl", "SUPPORTED_PLATFORMS")
load("//core/platforms:limits.bzl", "LIMITS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//typescript/private/playwright:pins.bzl", "playwright_compatible_with")

visibility("private")

_ProbeInfo = provider(doc = "The constraints the Playwright compatibility select resolves to.", fields = ["constraints"])

def _probe_impl(ctx):
    return [_ProbeInfo(constraints = [str(constraint.label) for constraint in ctx.attr.constraints])]

_probe = rule(
    implementation = _probe_impl,
    attrs = {"constraints": attr.label_list()},
)

def _impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.expected, analysistest.target_under_test(env)[_ProbeInfo].constraints)
    return analysistest.end(env)

def _make(platform):
    label = platform + "_no_msvc" if platform.startswith("windows") else platform
    return analysistest.make(
        _impl,
        attrs = {
            "expected": attr.string_list(),
            "_platform": attr.label(default = Label("//tools/platforms:" + label), providers = [platform_common.PlatformInfo]),
        },
        config_settings = {"//command_line_option:platforms": [str(Label("//tools/platforms:" + label))]},
    )

_linux_arm64_test = _make("linux_arm64")
_linux_x86_64_test = _make("linux_x86_64")
_macos_arm64_test = _make("macos_arm64")
_windows_arm64_test = _make("windows_arm64")
_windows_x86_64_test = _make("windows_x86_64")

_TESTS = {
    "linux_arm64": _linux_arm64_test,
    "linux_x86_64": _linux_x86_64_test,
    "macos_arm64": _macos_arm64_test,
    "windows_arm64": _windows_arm64_test,
    "windows_x86_64": _windows_x86_64_test,
}

def playwright_compatibility_tests(name):
    """Checks that the compatibility select accepts the pinned platforms and rejects the others."""
    _probe(name = name + "_probe", constraints = playwright_compatible_with())
    platforms = sorted(SUPPORTED_PLATFORMS)
    if platforms != sorted(_TESTS.keys()):
        fail("compatibility tests cover %s, want %s" % (sorted(_TESTS.keys()), platforms))
    starlark_test(
        name = name + "_limit",
        checks = [expect_equal(
            "the documented platforms are the platforms with a pinned build",
            sorted(LIMITS["typescript_playwright"]["platforms"]),
            sorted(DATA["cells"].keys()),
        )],
        mode = "load",
        size = "small",
    )
    tests = [":" + name + "_limit"]
    for platform in platforms:
        _TESTS[platform](
            name = name + "_" + platform,
            expected = [] if platform in DATA["cells"] else unsupported("typescript_playwright"),
            size = "small",
            target_under_test = ":" + name + "_probe",
        )
        tests.append(":" + name + "_" + platform)
    native.test_suite(name = name, tests = tests)
