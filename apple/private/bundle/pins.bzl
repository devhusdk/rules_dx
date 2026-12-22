"""Default Xcode version of the Apple app rules; the data is in apple/pins.json."""

load("//core/pins:dx_apple.bzl", "DATA")

visibility(["//apple/private/ios", "//apple/private/macos", "//apple/tests", "//apple/tests/fixtures/rules_apple_covmap"])

XCODE_VERSION = DATA["xcode_version"]
