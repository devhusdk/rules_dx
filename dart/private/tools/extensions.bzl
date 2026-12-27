"""The extension for the locks of rules_dx's own Dart tools, so their versions take no part in the choice for a consumer's packages."""

load("@rules_dart//dart/pub:extensions.bzl", _pub = "pub")

visibility("private")

tool_pub = _pub
