"""The host platforms rules_flutter ships a Flutter SDK for and rules_dx advertises."""

load("//core:platform_support.bzl", "platform_support")

visibility("private")

PLATFORM_SUPPORT = platform_support([Label("//core/platforms:flutter"), Label("@platforms//os:android"), Label("@platforms//os:ios"), Label("@rules_dart//dart/constraints:js"), Label("@rules_dart//dart/constraints:wasm")], "flutter")
