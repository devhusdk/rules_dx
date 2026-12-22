"""Android native tuple and API level coverage."""

load("//android/private/platforms:defs.bzl", "effective_api_level")
load("//android/private/platforms:validate.bzl", "TUPLES", "android_cxx_runtime_errors", "android_tuple_errors")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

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
        expect_equal("zero api means the floor", effective_api_level(0), 31),
        expect_equal("explicit api wins", effective_api_level(34), 34),
        expect_equal("supported tuple is clean", android_tuple_errors("device", 31), []),
        expect_equal("zero api is clean", android_tuple_errors("emulator", 0), []),
        expect_equal(
            "unknown tuple fails",
            android_tuple_errors("watch", 31),
            ["android: unknown tuple 'watch': want device, emulator"],
        ),
        expect_equal(
            "downgraded api fails",
            android_tuple_errors("device", 29),
            ["android: api_level 29 is below 31"],
        ),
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
