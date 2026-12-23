"""The rebuilt_identical_test for Android packages."""

load("@rules_android//rules:dex_desugar_aspect.bzl", "dex_desugar_aspect")
load(":action_replay.bzl", "full_replay_aspect_requiring")
load(":rebuilt_identical.bzl", "rebuilt_identical_rule")

visibility("//android/tests/...")

# Why: `android_binary` applies `dex_desugar_aspect` to its deps, and no other aspect sees the actions of that one unless it requires it.
_android_replay_aspect = full_replay_aspect_requiring([dex_desugar_aspect])

android_rebuilt_identical_test = rebuilt_identical_rule(_android_replay_aspect)
