"""The rebuilt_identical_test for Flutter, which sees the kernel modules of a test and the dexing of an APK."""

load("@rules_android//rules:dex_desugar_aspect.bzl", "dex_desugar_aspect")
load("@rules_flutter//flutter/private:flutter_module.bzl", "flutter_module_aspect")
load(":action_replay.bzl", "full_replay_aspect_requiring")
load(":rebuilt_identical.bzl", "rebuilt_identical_rule")

visibility("//flutter/tests/...")

_flutter_replay_aspect = full_replay_aspect_requiring([dex_desugar_aspect, flutter_module_aspect])

flutter_rebuilt_identical_test = rebuilt_identical_rule(_flutter_replay_aspect)
