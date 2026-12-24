"""The rebuilt_identical_test for Apple, which sees the module maps of C libraries that Swift imports."""

load("@rules_swift//swift:swift_clang_module_aspect.bzl", "swift_clang_module_aspect")
load(":action_replay.bzl", "full_replay_aspect_requiring")
load(":rebuilt_identical.bzl", "rebuilt_identical_rule")

visibility("//apple/tests/...")

_apple_replay_aspect = full_replay_aspect_requiring([swift_clang_module_aspect])

apple_rebuilt_identical_test = rebuilt_identical_rule(_apple_replay_aspect)
