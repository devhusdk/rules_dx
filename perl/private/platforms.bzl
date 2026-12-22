"""The platforms the Perl wrappers accept, from perl/lang.json."""

load("//core:platform_support.bzl", "platform_support")

visibility("private")

PLATFORM_SUPPORT = platform_support([Label("//core/platforms:perl")], "perl")
