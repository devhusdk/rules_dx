"""Tests for the execution platforms and toolchains Swift targets build with."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//swift/private/platforms:settings.bzl", "swift_platform_settings")

_APPLE = "@@+x+local_config_apple_cc_toolchains//:all"
_LINUX_X86_64 = ["@platforms//cpu:x86_64", "@platforms//os:linux"]
_LINUX_AARCH64 = ["@platforms//cpu:aarch64", "@platforms//os:linux"]
_MACOS = ["@platforms//cpu:aarch64", "@platforms//os:macos"]

def _settings(toolchains = []):
    return {
        "//command_line_option:extra_execution_platforms": [],
        "//command_line_option:extra_toolchains": toolchains,
    }

def _attr(platforms = [], toolchains = []):
    return struct(platforms = platforms, _swift_extra_toolchains = toolchains)

def _run(settings, attr, *host_constraints):
    return swift_platform_settings(settings, attr, attr.platforms, *host_constraints)

def transition_test_suite(name):
    """Declares the transition tests."""
    toolchains = "//command_line_option:extra_toolchains"
    platforms = "//command_line_option:extra_execution_platforms"
    apple = _attr([], [_APPLE])
    apple_once = _run(_settings(["//a:b"]), apple)
    cross_target = str(Label("//swift/private/platforms:exec_linux_aarch64"))
    cross_host = str(Label("//swift/private/platforms:exec_linux_x86_64"))
    cross = _run(_settings(), _attr([cross_target]), _LINUX_X86_64)
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "a linux target leaves extra toolchains untouched",
                _run(_settings(["//a:b"]), _attr(["//swift/private/platforms:exec_linux_x86_64"]))[toolchains],
                ["//a:b"],
            ),
            expect_equal(
                "a cross build adds the host platform",
                cross[platforms],
                [cross_host],
            ),
            expect_equal(
                "a cross build transition is idempotent",
                _run(cross, _attr([cross_target]), _LINUX_X86_64),
                cross,
            ),
            expect_equal(
                "a native arm64 linux build keeps the target platform",
                _run(_settings(), _attr([cross_target]), _LINUX_AARCH64)[platforms],
                [cross_target],
            ),
            expect_equal(
                "a macos host keeps the requested platform",
                _run(_settings(), _attr(["//a:p"]), _MACOS)[platforms],
                ["//a:p"],
            ),
            expect_equal(
                "the apple toolchain comes first",
                apple_once[toolchains],
                [_APPLE, "//a:b"],
            ),
            expect_equal(
                "the apple toolchain transition is idempotent",
                _run(apple_once, apple),
                apple_once,
            ),
            expect_equal(
                "no platforms and no toolchains stay empty",
                _run(_settings(), _attr())[toolchains],
                [],
            ),
        ],
    )
