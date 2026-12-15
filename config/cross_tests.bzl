"""Keeps tests that fetch toolchains for a platform other than the host out of the build unless --//config:cross_tests, which --config=ci sets; under it each test runs on one runner host, not on every host."""

load("@bazel_skylib//lib:selects.bzl", "selects")
load("@bazel_skylib//rules:common_settings.bzl", "bool_flag")
load("//core:platform_key.bzl", "only_on", "platform_constraints")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")

visibility(["//..."])

# CI sets --//config:cross_tests on every host, so a test that checks a fixed
# foreign exec or target platform gives the same answer on each of them. It runs
# on this host only: the cheapest runner, and the one the host-only cells of most
# of these tests (host = "linux_x86_64") already run on.
CROSS_TESTS_RUNNER = "linux_x86_64"

def cross_tests_flag(name):
    """Declares the name flag, name_on that matches it, name_host_<host> that matches a <host> top-level platform, name_on_<host> that matches both, and name_or_<host> that matches either."""
    bool_flag(
        name = name,
        build_setting_default = False,
    )
    native.config_setting(
        name = name + "_on",
        flag_values = {":" + name: "true"},
    )
    for host in HOST_PLATFORMS:
        native.config_setting(
            name = "%s_host_%s" % (name, host),
            constraint_values = platform_constraints(host),
        )
        native.config_setting(
            name = "%s_on_%s" % (name, host),
            flag_values = {":" + name: "true"},
            constraint_values = platform_constraints(host),
        )
        selects.config_setting_group(
            name = "%s_or_%s" % (name, host),
            match_any = [":%s_on" % name, ":%s_host_%s" % (name, host)],
        )

def cross_tests_settings(host = None, runner = CROSS_TESTS_RUNNER):
    """Returns the //config:cross_tests settings under which cross_tests_compatible_with keeps a test."""
    if runner == None:
        return [Label("//config:cross_tests_on") if host == None else Label("//config:cross_tests_or_" + host)]
    if host == None:
        return [Label("//config:cross_tests_on_" + runner)]

    # Two host platforms differ in os or cpu, so both settings match only when
    # host == runner, and then cross_tests_on_<runner> refines cross_tests_host_<host>.
    return [Label("//config:cross_tests_on_" + runner), Label("//config:cross_tests_host_" + host)]

# runner names the host that runs the test under the flag: pass the one host whose
# other constraints the test meets when CROSS_TESTS_RUNNER cannot run it. runner =
# None keeps the test on every host under the flag, for a test whose host is part
# of what it checks, such as a cross build from that host.
def cross_tests_compatible_with(host = None, runner = CROSS_TESTS_RUNNER):
    """Returns a target_compatible_with select that keeps a test on the runner host under --//config:cross_tests and, when host is a platform key, on that host without it."""
    return only_on(cross_tests_settings(host, runner))
