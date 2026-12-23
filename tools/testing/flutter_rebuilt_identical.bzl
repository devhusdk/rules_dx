"""The rebuilt_identical_test for Flutter apps."""

load("@rules_android//rules:dex_desugar_aspect.bzl", "dex_desugar_aspect")
load("@rules_dart//dart:utils.bzl", "dart_module_aspect")
load(":action_replay.bzl", "full_replay_aspect_requiring")
load(":rebuilt_identical.bzl", "rebuilt_identical_rule")

visibility("//flutter/tests/...")

# Why: `flutter_test` applies a private aspect made with the same arguments to its deps, and no other aspect sees the actions of that one. This one declares the same actions.
_flutter_module_aspect = dart_module_aspect(
    Label("@rules_flutter//flutter/private:flutter_kernel_sdk"),
    exec_toolchains = [Label("@rules_flutter//flutter:exec_tools_toolchain_type")],
)

_flutter_replay_aspect = full_replay_aspect_requiring([dex_desugar_aspect, _flutter_module_aspect])

flutter_rebuilt_identical_test = rebuilt_identical_rule(_flutter_replay_aspect)
