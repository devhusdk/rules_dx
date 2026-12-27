"""Module extensions for the hubs of the Java quality tools."""

load("@rules_jvm_external//:extensions.bzl", _maven = "maven")

visibility("private")

quality_maven = _maven
