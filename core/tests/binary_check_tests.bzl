"""Analysis tests that a platform check adds its report to a wrapped program, and that a platform without one adds nothing."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:binary_check.bzl", "FAKE_BINARY_CHECK_SETTINGS", "program_check_tests", "program_subject")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

def _groups_test(reports, config_settings):
    def _check(env, target):
        name = target.label.name
        want = {
            "_validation": sorted([name + "_upstream.stamp"] + [name + report for report in reports]),
            "program": [name + "_upstream"],
        }
        groups = target[OutputGroupInfo]
        asserts.equals(env, want, {
            group: sorted([file.basename for file in getattr(groups, group).to_list()])
            for group in want
        })

    return target_test(_check, config_settings = config_settings)

_checked_groups_test = _groups_test([".binary_check.txt"], FAKE_BINARY_CHECK_SETTINGS)

_unchecked_groups_test = _groups_test([], {})

def binary_check_tests(name):
    """Declares one wrapped program and the tests of its output groups and of the program it hands to the check."""
    subject = name + "_subject"
    program_subject(name = subject)
    program_check_tests(name = name + "_program", programs = [":" + subject])
    _checked_groups_test(name = name + "_checked", size = "small", target_under_test = ":" + subject)
    _unchecked_groups_test(name = name + "_unchecked", size = "small", target_under_test = ":" + subject)
    native.test_suite(name = name, tests = [":" + name + suffix for suffix in ["_checked", "_program", "_unchecked"]])
