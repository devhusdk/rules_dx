"""Go module extension of a module that depends only on Gazelle."""

load("@gazelle//:extensions.bzl", _go_deps = "go_deps")

go_deps = _go_deps
