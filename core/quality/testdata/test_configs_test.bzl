"""Unit test for the quality test configuration table."""

load("//core/quality:buf_breaking_tests.bzl", "BUF_BREAKING_CONFIGS")
load("//core/quality:consumer_policy_tests.bzl", "CONSUMER_POLICY_CONFIGS", "POLICY_CONFIG_TEST_CONFIGS")
load("//core/quality:real_pipeline_tests.bzl", "UNSUPPORTED_PLATFORM_CONFIG")
load("//core/quality/testdata/steady_sources:families.bzl", "STEADY_CASES")
load("//core/quality/tests/testdata/scalafix_aux:results.bzl", "SCALAFIX_CONFIG")
load("//core/quality/tests/testdata/spotbugs_owned:results.bzl", "SPOTBUGS_CONFIG")
load("//core/testing:defs.bzl", "expect_equal", "expect_true", "starlark_test")
load("//core/testing:test_configs.bzl", "MAX_TEST_CONFIGS", "TEST_CONFIGS", "TEST_CONFIG_SETTINGS")
load(":real_result_cases.bzl", "REAL_RESULT_CASES")
load(":tool_override_tests.bzl", "TOOL_OVERRIDE_CONFIGS")

visibility("private")

def test_configs_test(name):
    """Declares the table test: entry limit, distinct entries, every entry used."""
    names = sorted(TEST_CONFIGS.keys())
    equal = [
        a + " == " + b
        for i, a in enumerate(names)
        for b in names[i + 1:]
        if TEST_CONFIGS[a] == TEST_CONFIGS[b]
    ]
    used = {case["config"]: True for case in REAL_RESULT_CASES + STEADY_CASES}
    for config in BUF_BREAKING_CONFIGS + CONSUMER_POLICY_CONFIGS + POLICY_CONFIG_TEST_CONFIGS + TOOL_OVERRIDE_CONFIGS + [SCALAFIX_CONFIG, SPOTBUGS_CONFIG, UNSUPPORTED_PLATFORM_CONFIG]:
        used[config] = True
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_true("%d entries stay within the limit of %d" % (len(names), MAX_TEST_CONFIGS), len(names) <= MAX_TEST_CONFIGS),
            expect_equal("every entry declares exactly the shared settings", [config for config in names if sorted(TEST_CONFIGS[config].keys()) != TEST_CONFIG_SETTINGS], []),
            expect_equal("no two entries are equal", equal, []),
            expect_equal("every entry is used", sorted(used.keys()), names),
        ],
    )
