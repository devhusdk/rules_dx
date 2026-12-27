"""The source classes of the swift_* rules."""

load("//core/quality:sources.bzl", "UPSTREAM_CC_CLASS_EXTENSIONS")

visibility(["//swift/private", "//swift/private/quality"])

SWIFT_SOURCE_SPECS = [("swift", "swift")]

SWIFT_AND_C_SOURCE_SPECS = SWIFT_SOURCE_SPECS + [(k, UPSTREAM_CC_CLASS_EXTENSIONS[k]) for k in ("c", "cpp")]
