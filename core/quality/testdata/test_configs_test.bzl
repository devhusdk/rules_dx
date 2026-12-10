"""Unit tests for the quality test configuration table and split action requirements."""

load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load("//core/quality:buf_breaking_tests.bzl", "BUF_BREAKING_CONFIGS")
load("//core/quality:consumer_policy_tests.bzl", "CONSUMER_POLICY_CONFIGS", "POLICY_CONFIG_TEST_CONFIGS")
load("//core/quality:real_core.bzl", "quality_execution_requirements")
load("//core/quality/tests/testdata/scalafix_aux:results.bzl", "SCALAFIX_CONFIG")
load("//core/quality/tests/testdata/spotbugs_owned:results.bzl", "SPOTBUGS_CONFIG")
load(":cache_key_tests.bzl", "CACHE_KEY_CONFIGS")
load(":real_result_cases.bzl", "REAL_RESULT_CASES")
load(":test_configs.bzl", "MAX_TEST_CONFIGS", "TEST_CONFIGS", "TEST_CONFIG_SETTINGS")
load(":tool_override_tests.bzl", "TOOL_OVERRIDE_CONFIGS")

visibility("private")

def _table_impl(ctx):
    env = unittest.begin(ctx)
    names = sorted(TEST_CONFIGS.keys())
    asserts.true(env, len(names) <= MAX_TEST_CONFIGS, "%d entries, limit %d" % (len(names), MAX_TEST_CONFIGS))
    asserts.equals(env, [], [name for name in names if sorted(TEST_CONFIGS[name].keys()) != TEST_CONFIG_SETTINGS])
    equal = [
        a + " == " + b
        for i, a in enumerate(names)
        for b in names[i + 1:]
        if TEST_CONFIGS[a] == TEST_CONFIGS[b]
    ]
    asserts.equals(env, [], equal)
    used = {case["config"]: True for case in REAL_RESULT_CASES}
    for name in BUF_BREAKING_CONFIGS + CACHE_KEY_CONFIGS + CONSUMER_POLICY_CONFIGS + POLICY_CONFIG_TEST_CONFIGS + TOOL_OVERRIDE_CONFIGS + [SCALAFIX_CONFIG, SPOTBUGS_CONFIG]:
        used[name] = True
    asserts.equals(env, names, sorted(used.keys()))
    return unittest.end(env)

_table_test = unittest.make(_table_impl)

def test_configs_test(name):
    """Declares the table test: entry limit, distinct entries, every entry used."""
    _table_test(name = name, size = "small")

def _requirements_impl(ctx):
    env = unittest.begin(ctx)
    for kind in ["plan", "parse"]:
        requirements = quality_execution_requirements(kind)
        asserts.equals(env, "1", requirements.get("no-remote-cache"), kind + " skips the remote cache")
        asserts.equals(env, "1", requirements.get("supports-workers"), kind + " runs as a worker")
    asserts.equals(env, None, quality_execution_requirements("exec").get("no-remote-cache"), "exec uses the remote cache")
    return unittest.end(env)

_requirements_test = unittest.make(_requirements_impl)

def quality_requirements_test(name):
    """Declares the test that plan and parse skip the remote cache and exec does not."""
    _requirements_test(name = name, size = "small")
