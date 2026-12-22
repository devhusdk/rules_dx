"""Android native tuple and API level coverage."""

load("//android/private/platforms:defs.bzl", "min_os_level")
load("//android/private/platforms:validate.bzl", "TUPLES", "android_cxx_runtime_errors")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

visibility("private")

def _platform_checks():
    return [
        expect_equal("device tuple", TUPLES["device"], struct(
            constraints = [str(Label("@platforms//os:android")), str(Label("@platforms//cpu:aarch64"))],
            cpu = "arm64",
            rust_triple = "aarch64-linux-android",
        )),
        expect_equal("emulator tuple", TUPLES["emulator"], struct(
            constraints = [str(Label("@platforms//os:android")), str(Label("@platforms//cpu:x86_64"))],
            cpu = "x86_64",
            rust_triple = "x86_64-linux-android",
        )),
        expect_equal("an unset min_os means the floor", min_os_level({}), 0),
        expect_equal("the floor is not set twice", min_os_level({"android": "31"}), 0),
        expect_equal("a higher min_os wins", min_os_level({"android": "34"}), 34),
        expect_equal(
            "known runtimes are clean",
            [android_cxx_runtime_errors(runtime) for runtime in ["shared", "static", "none"]],
            [[], [], []],
        ),
        expect_equal(
            "unknown runtime fails",
            android_cxx_runtime_errors("system"),
            ["android: cxx_runtime 'system' is unknown: want shared, static, none"],
        ),
    ]

android_platform_tests = load_tests(_platform_checks)
