"""The transition that moves an iOS app wrapper to its platform."""

load("//apple/private/bundle:defs.bzl", "app_transition")
load(":validate.bzl", "IOS_PLATFORMS")

visibility(["//apple/tests", "//flutter/private"])

def ios_app_transition(settings = {}, unless_debug = {}):
    """Returns the rule transition of an iOS app wrapper holding PLATFORMS_ATTRS, with settings beside the ones every app takes and those in unless_debug where `-c dbg` did not ask for the build."""
    return app_transition(
        "ios",
        "//command_line_option:ios_multi_cpus",
        lambda attr: [IOS_PLATFORMS[name].cpu for name in attr.platforms],
        settings,
        unless_debug,
    )
