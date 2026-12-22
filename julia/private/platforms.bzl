"""The platforms Julia ships a runtime for."""

load("//core:platform_support.bzl", "lang_platforms", "platform_support")

visibility(["//core/quality", "//julia/tests"])

JULIA_PLATFORMS = lang_platforms("julia")

PLATFORM_SUPPORT = platform_support([Label("//core/platforms:julia")], "julia")
