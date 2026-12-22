"""Analysis test that the platform of an iOS app changes the configuration it builds in."""

load("//apple/private/ios:defs.bzl", "ios_app_transition")
load("//core:platform.bzl", "PLATFORMS_ATTRS", "PLATFORM_LABELS")
load("//tools/testing:platform_config.bzl", "platform_config_subject_rule", "platform_config_test")

visibility("private")

_ios_app_subject = platform_config_subject_rule(ios_app_transition(), PLATFORMS_ATTRS)

def _moved_to(platform):
    return {"platforms": [platform], "platforms_move_to": str(PLATFORM_LABELS[platform])}

def apple_platform_config_test(name, size):
    platform_config_test(
        name = name,
        size = size,
        subject_rule = _ios_app_subject,
        constraints = ["@platforms//os:ios", "@platforms//cpu:aarch64", "@platforms//cpu:x86_64"],
        subjects = {
            "device": (_moved_to("ios_arm64"), "ios,aarch64"),
            "simulator": (_moved_to("ios_sim_x86_64"), "ios,x86_64"),
        },
    )
