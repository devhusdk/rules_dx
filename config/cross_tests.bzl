"""Keeps tests that fetch toolchains for a platform other than the host out of the build unless --//config:cross_tests, which --config=ci sets."""

load("@bazel_skylib//lib:selects.bzl", "selects")
load("@bazel_skylib//rules:common_settings.bzl", "bool_flag")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")

visibility(["//..."])

_INCOMPATIBLE = ["@platforms//:incompatible"]

def cross_tests_flag(name):
    """Declares the name flag, name_on that matches it, and name_or_<host> that matches it or a <host> top-level platform."""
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
            visibility = ["//visibility:private"],
        )
        selects.config_setting_group(
            name = "%s_or_%s" % (name, host),
            match_any = [":%s_on" % name, ":%s_host_%s" % (name, host)],
        )

def cross_tests_compatible_with(host = None):
    """Returns a target_compatible_with select that keeps a test only under --//config:cross_tests or, when host is a platform key, on that host too."""
    setting = Label("//config:cross_tests_on") if host == None else Label("//config:cross_tests_or_" + host)
    return select({
        setting: [],
        "//conditions:default": _INCOMPATIBLE,
    })
