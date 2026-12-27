"""Public Go module extensions."""

load("@gazelle//:extensions.bzl", _go_deps = "go_deps")
load("@rules_go//go:extensions.bzl", _go_sdk = "go_sdk")

go = _go_sdk
go_deps = _go_deps
