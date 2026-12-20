"""The determinism check every prebuilt tool passes before its bytes ship."""

load("//core:platform_key.bzl", "only_on", "platform_settings")
load("//tools/testing:rebuilt_identical.bzl", "rebuilt_identical_test")
load(":tools.bzl", "PREBUILT_TOOLS", "TOOLS")

visibility("public")

def prebuilt_determinism_tests(name):
    """Declares a rebuilt_identical_test per prebuilt tool on the platforms it ships for, and the suite name of them all.

    Each test builds the tool twice, in two output trees, and fails when the bytes differ. The
    tests are manual: they build every prebuilt tool from source, which only the prebuilt workflow does.

    Args:
        name: Name of the test suite.
    """
    keys = sorted({key: None for tool in PREBUILT_TOOLS for key in TOOLS[tool].platforms if key != "any"}.keys())
    platform_settings(name = name + "_platforms", names = keys)
    tests = []
    for tool in PREBUILT_TOOLS:
        platforms = TOOLS[tool].platforms
        rebuilt_identical_test(
            name = tool + "_rebuilt_identical_test",
            size = "small",
            target = TOOLS[tool].source,
            tags = ["manual"],
            target_compatible_with = [] if platforms == ["any"] else only_on([":" + key for key in platforms]),
        )
        tests.append(":" + tool + "_rebuilt_identical_test")
    native.test_suite(
        name = name,
        tags = ["manual"],
        tests = tests,
    )
