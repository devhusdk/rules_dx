"""Default Xcode version and deployment targets of the Apple app rules; the data is in apple/pins.json."""

load("//core/pins:dx_apple.bzl", "DATA")

visibility(["//apple/private/ios", "//apple/private/macos", "//apple/tests", "//apple/tests/fixtures/rules_apple_covmap"])

_PINS = DATA

XCODE_VERSION = _PINS["xcode_version"]

IOS_DEPLOYMENT = _PINS["deployment"]["ios"]

MACOS_DEPLOYMENT = _PINS["deployment"]["macos"]
