"""The Go SDK that runs on the host, for Gazelle."""

load("@go_host_compatible_sdk_label//:defs.bzl", _HOST_COMPATIBLE_SDK = "HOST_COMPATIBLE_SDK")

visibility("@gazelle//...")

HOST_COMPATIBLE_SDK = _HOST_COMPATIBLE_SDK
