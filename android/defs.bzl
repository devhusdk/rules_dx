"""Public Android API."""

load("//android/private/library:defs.bzl", _android_resources = "android_resources")
load(
    "//android/private/packaging:defs.bzl",
    _android_apk = "android_apk",
    _android_apk_set = "android_apk_set",
    _android_sign = "android_sign",
)

android_apk = _android_apk
android_apk_set = _android_apk_set
android_resources = _android_resources
android_sign = _android_sign
