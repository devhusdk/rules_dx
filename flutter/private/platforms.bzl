"""The host platforms rules_flutter ships a Flutter SDK for and rules_dx advertises."""

load("//core:platform_support.bzl", "platform_support")

visibility("private")

# Why: the platforms Flutter publishes an SDK for or builds apps for; the ruleset's support declaration, not a limit on one check.
PLATFORM_SUPPORT = platform_support([Label("//core/platforms:flutter"), Label("@platforms//os:android"), Label("@platforms//os:ios"), Label("@rules_dart//dart/constraints:js"), Label("@rules_dart//dart/constraints:wasm")], "flutter")
