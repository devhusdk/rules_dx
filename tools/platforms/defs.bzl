"""Constraints the CI host platforms add on top of @platforms//host, and the rules_dx platform of this host."""

load("@dx_platforms//:host.bzl", "HOST")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")

WINDOWS_MSVC_HOST_CONSTRAINTS = ["@llvm//constraints/windows/abi:msvc"]

HOST_PLATFORM = Label("//tools/platforms:" + HOST) if HOST in HOST_PLATFORMS else Label("@platforms//host")
