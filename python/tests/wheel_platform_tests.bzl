"""Analysis tests that a platform picks its wheels for the rules_dx version floors, whatever the host runs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core/modules:platforms.bzl", "GLIBC_FLOOR", "MIN_OS_FLOOR")

visibility("private")

_WheelTagsInfo = provider(doc = "The wheel platform tags a configuration accepts.", fields = ["tags"])

def _wheel_tags_probe_impl(ctx):
    return [_WheelTagsInfo(tags = ctx.attr.accepted)]

_wheel_tags_probe = rule(
    implementation = _wheel_tags_probe_impl,
    attrs = {"accepted": attr.string_list(mandatory = True)},
)

def _tag(prefix, version, arch, newer = 0):
    major, minor = version.split(".")
    return "%s_%s_%d_%s" % (prefix, major, int(minor) + newer, arch)

_GLIBC = _tag("manylinux", GLIBC_FLOOR, "x86_64")
_NEWER_GLIBC = _tag("manylinux", GLIBC_FLOOR, "x86_64", newer = 1)
_MACOS = _tag("macosx", MIN_OS_FLOOR["macos"], "arm64")
_NEWER_MACOS = _tag("macosx", MIN_OS_FLOOR["macos"], "arm64", newer = 1)
_WINDOWS = "win_amd64"

def _accepts_test(platform, tags):
    def impl(env, target):
        asserts.equals(env, tags, target[_WheelTagsInfo].tags)

    return platform_target_test(
        impl,
        config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))},
    )

_linux_test = _accepts_test("linux_x86_64", [_GLIBC])
_macos_test = _accepts_test("macos_arm64", [_MACOS])
_windows_test = _accepts_test("windows_x86_64", [_WINDOWS])

def wheel_platform_tests(name):
    """Tests which wheels Linux, macOS and Windows accept.

    Args:
        name: The prefix of the test names.
    """
    accepted = []
    for tag in [_GLIBC, _NEWER_GLIBC, _MACOS, _NEWER_MACOS, _WINDOWS]:
        accepted += select({
            Label("@rules_py//uv/private/constraints/platform:" + tag): [tag],
            "//conditions:default": [],
        })
    probe = name + "_probe"
    _wheel_tags_probe(
        name = probe,
        testonly = True,
        accepted = accepted,
    )
    for platform, test in {"linux": _linux_test, "macos": _macos_test, "windows": _windows_test}.items():
        test(
            name = name + "_" + platform + "_test",
            size = "small",
            target_under_test = ":" + probe,
        )
