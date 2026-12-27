"""The nogo that `go_toolchain.nogo` chooses, for the Go rules."""

load("@io_bazel_rules_nogo//:scope.bzl", _CONFIGURED = "CONFIGURED", _EXCLUDES = "EXCLUDES", _INCLUDES = "INCLUDES")

visibility("@rules_go//...")

CONFIGURED = _CONFIGURED
EXCLUDES = _EXCLUDES
INCLUDES = _INCLUDES
NOGO = Label("@io_bazel_rules_nogo//:nogo")
