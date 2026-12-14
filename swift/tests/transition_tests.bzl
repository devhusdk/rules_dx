"""Tests for the execution platforms and toolchains Swift targets build with."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//swift/private/platforms:settings.bzl", "swift_platform_settings")

_APPLE = "@@+x+local_config_apple_cc_toolchains//:all"
_EXEC_HOST = str(Label("//swift/private/platforms:exec_host"))

def _settings(toolchains = []):
    return {
        "//command_line_option:extra_execution_platforms": [],
        "//command_line_option:extra_toolchains": toolchains,
    }

def _attr(platforms = [], toolchains = []):
    return struct(platforms = platforms, _swift_extra_toolchains = toolchains)

def _run(settings, attr):
    return swift_platform_settings(settings, attr, attr.platforms)

def transition_test_suite(name):
    """Declares the transition tests."""
    toolchains = "//command_line_option:extra_toolchains"
    platforms = "//command_line_option:extra_execution_platforms"
    apple = _attr([], [_APPLE])
    apple_once = _run(_settings(["//a:b"]), apple)
    cross_target = str(Label("//swift/private/platforms:exec_linux_aarch64"))
    native_target = str(Label("//swift/private/platforms:exec_linux_x86_64"))
    cross = _run(_settings(), _attr([cross_target]))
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
                "the host comes before every linux platform",
                cross[platforms],
                [_EXEC_HOST, cross_target, native_target],
            ),
            expect_equal(
                "every linux cpu gets the same execution platforms",
                _run(_settings(), _attr([native_target]))[platforms],
                cross[platforms],
            ),
            expect_equal(
                "the host comes before another requested platform",
                _run(_settings(), _attr(["//a:windows"]))[platforms],
                [_EXEC_HOST, "//a:windows"],
            ),
            expect_equal(
                "the transition is idempotent",
                _run(cross, _attr([cross_target])),
                cross,
            ),
            expect_equal(
                "requesting the host platform lists it once",
                _run(_settings(), _attr([_EXEC_HOST]))[platforms],
                [_EXEC_HOST],
            ),
            expect_equal(
                "existing execution platforms follow",
                _run({platforms: ["//a:p"], toolchains: []}, _attr([cross_target]))[platforms],
                [_EXEC_HOST, cross_target, native_target, "//a:p"],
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
