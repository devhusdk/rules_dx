"""Android Java and Kotlin libraries over the qualified upstream rules."""

load("@rules_android//rules:rules.bzl", _android_library = "android_library")
load("@rules_kotlin//kotlin:android.bzl", _kt_android_library = "kt_android_library")
load("//core:cells.bzl", "unsupported_constraint")

visibility(["//android", "//android/private/packaging", "//android/tests"])

SDK_COMPATIBLE_WITH = select({
    Label("//core/platforms:linux_arm64"): [Label("@platforms//:incompatible"), unsupported_constraint("android")],
    "//conditions:default": [],
})

def _sdk_kwargs(kwargs):
    return kwargs | {"target_compatible_with": kwargs.get("target_compatible_with", []) + SDK_COMPATIBLE_WITH}

def android_java_library(**kwargs):
    """Android Java library over rules_android android_library."""
    _android_library(**_sdk_kwargs(kwargs))

def android_kotlin_library(**kwargs):
    """Android Kotlin library over rules_kotlin kt_android_library."""
    _kt_android_library(**_sdk_kwargs(kwargs))
