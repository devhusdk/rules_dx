"""Analysis tests that cross_tests_compatible_with keeps a test on its runner host under --//config:cross_tests and on its own host without it."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load(":cross_tests.bzl", "cross_tests_settings")

visibility("private")

_MatchedInfo = provider(doc = "The cross_tests_settings variants whose select matched.", fields = ["matched"])

# Each variant is the (host, runner) pair a test passes to cross_tests_compatible_with.
_VARIANTS = {
    "default": (None, "linux_x86_64"),
    "every_host": (None, None),
    "every_host_or_macos": ("macos_arm64", None),
    "macos_or_runner": ("macos_arm64", "linux_x86_64"),
    "runner_arm64": (None, "linux_arm64"),
    "runner_host": ("linux_x86_64", "linux_x86_64"),
}

def _probe_impl(ctx):
    return [_MatchedInfo(matched = sorted(ctx.attr.matched))]

_probe = rule(
    implementation = _probe_impl,
    attrs = {"matched": attr.string_list(doc = "The variants whose settings match, from one select per variant.")},
)

def _check(env, target):
    asserts.equals(env, sorted(env.ctx.attr.want), target[_MatchedInfo].matched)

def _case(platform, cross_tests):
    return platform_target_test(
        _check,
        attrs = {"want": attr.string_list(doc = "The variants that keep a test on this platform and flag value.")},
        config_settings = {
            "//command_line_option:platforms": [str(Label("//tools/platforms:" + platform))],
            str(Label("//config:cross_tests")): cross_tests,
        },
    )

_linux_x86_64_on_test = _case("linux_x86_64", True)
_linux_x86_64_off_test = _case("linux_x86_64", False)
_linux_arm64_on_test = _case("linux_arm64", True)
_macos_arm64_on_test = _case("macos_arm64", True)
_macos_arm64_off_test = _case("macos_arm64", False)
_windows_x86_64_on_test = _case("windows_x86_64_no_msvc", True)

def cross_tests_tests(name):
    """Declares one test per host platform and flag value that checks which variants keep a test there."""
    matched = []
    for variant, (host, runner) in _VARIANTS.items():
        matched = matched + select({setting: [variant] for setting in cross_tests_settings(host, runner)} | {"//conditions:default": []})
    _probe(name = name + "_subject", matched = matched, tags = ["manual"])
    subject = ":" + name + "_subject"
    cases = {
        "linux_x86_64_on": (_linux_x86_64_on_test, ["default", "every_host", "every_host_or_macos", "macos_or_runner", "runner_host"]),
        "linux_x86_64_off": (_linux_x86_64_off_test, ["runner_host"]),
        "linux_arm64_on": (_linux_arm64_on_test, ["every_host", "every_host_or_macos", "runner_arm64"]),
        "macos_arm64_on": (_macos_arm64_on_test, ["every_host", "every_host_or_macos", "macos_or_runner"]),
        "macos_arm64_off": (_macos_arm64_off_test, ["every_host_or_macos", "macos_or_runner"]),
        "windows_x86_64_on": (_windows_x86_64_on_test, ["every_host", "every_host_or_macos"]),
    }
    for case, (test, want) in cases.items():
        test(name = name + "_" + case, size = "small", target_under_test = subject, want = want)
    native.test_suite(name = name, tests = [":" + name + "_" + case for case in cases])
