"""Public Dart module extensions."""

load("@rules_dart//dart:extensions.bzl", _dart = "dart")
load("@rules_dart//dart/pub:extensions.bzl", _pub = "pub")

dart = _dart
pub = _pub
