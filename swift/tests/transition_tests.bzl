"""Tests for the execution platforms Swift targets build with."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//swift/private/platforms:settings.bzl", "swift_platform_settings")

visibility("private")

_PLATFORMS = "//command_line_option:extra_execution_platforms"
_EXEC_HOST = str(Label("//swift/private/platforms:exec_host"))

def _settings(platforms = []):
    return {_PLATFORMS: platforms}

def _attr(platforms = []):
    return struct(platforms = platforms)

def _run(settings, attr):
    return swift_platform_settings(settings, attr, attr.platforms)

def transition_test_suite(name):
    """Declares the transition tests."""
    cross_target = str(Label("//swift/private/platforms:exec_linux_aarch64"))
    native_target = str(Label("//swift/private/platforms:exec_linux_x86_64"))
    cross = _run(_settings(), _attr([cross_target]))
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "the host comes before every linux platform",
                cross[_PLATFORMS],
                [_EXEC_HOST, cross_target, native_target],
            ),
            expect_equal(
                "every linux cpu gets the same execution platforms",
                _run(_settings(), _attr([native_target]))[_PLATFORMS],
                cross[_PLATFORMS],
            ),
            expect_equal(
                "the host spelling of a linux cpu gets the same execution platforms",
                _run(_settings(), _attr([str(Label("//tools/platforms:swift_linux_x86_64"))]))[_PLATFORMS],
                cross[_PLATFORMS],
            ),
            expect_equal(
                "the host comes before another requested platform",
                _run(_settings(), _attr(["//a:windows"]))[_PLATFORMS],
                [_EXEC_HOST, "//a:windows"],
            ),
            expect_equal(
                "the transition is idempotent",
                _run(cross, _attr([cross_target])),
                cross,
            ),
            expect_equal(
                "requesting the host platform lists it once",
                _run(_settings(), _attr([_EXEC_HOST]))[_PLATFORMS],
                [_EXEC_HOST],
            ),
            expect_equal(
                "existing execution platforms follow",
                _run(_settings(["//a:p"]), _attr([cross_target]))[_PLATFORMS],
                [_EXEC_HOST, cross_target, native_target, "//a:p"],
            ),
            expect_equal(
                "no platforms leave the settings as they are",
                _run(_settings(["//a:p"]), _attr()),
                _settings(["//a:p"]),
            ),
        ],
    )
