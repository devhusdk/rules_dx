"""Public Android API."""

load("//android/private/library:defs.bzl", _android_resources = "android_resources")
load(
    "//android/private/packaging:defs.bzl",
    _android_adb_install = "android_adb_install",
    _android_adb_log = "android_adb_log",
    _android_adb_start = "android_adb_start",
    _android_apk = "android_apk",
    _android_apk_set = "android_apk_set",
    _android_check = "android_check",
    _android_sign = "android_sign",
)

android_adb_install = _android_adb_install
android_adb_log = _android_adb_log
android_adb_start = _android_adb_start
android_apk = _android_apk
android_apk_set = _android_apk_set
android_check = _android_check
android_resources = _android_resources
android_sign = _android_sign
