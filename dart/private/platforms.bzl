"""The platforms rules_dart ships a native SDK for."""

load("//core:platform_support.bzl", "lang_platforms", "platform_support")

visibility(["//core/quality", "//dart/tests"])

DART_PLATFORMS = lang_platforms("dart")

PLATFORM_SUPPORT = platform_support([Label("//core/platforms:dart")], "dart")
