"""Default Xcode version and deployment targets of the Apple app rules; the data is in apple/pins.json."""

load("//core/private/pins:dx_apple.bzl", "DATA")

_PINS = DATA

XCODE_VERSION = _PINS["xcode_version"]

IOS_DEPLOYMENT = _PINS["deployment"]["ios"]

MACOS_DEPLOYMENT = _PINS["deployment"]["macos"]
