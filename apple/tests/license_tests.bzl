"""Xcode license gate coverage."""

load("//apple/private/xcode:repos.bzl", "LICENSE_URL", "UNACCEPTED", "hub_build")
load("//core:license.bzl", "APPLE_XCODE")
load("//core/testing:defs.bzl", "expect_contains", "expect_true", "load_tests")

visibility("private")

def _checks():
    accepted = hub_build(True)
    unaccepted = hub_build(False)
    return [
        expect_contains("accepted hub declares the gate", accepted, 'name = "license"'),
        expect_contains("accepted hub has an empty error", accepted, 'error = ""'),
        expect_contains("unaccepted hub carries the message", unaccepted, json.encode(UNACCEPTED)),
        expect_contains("message names the id", UNACCEPTED, 'dx_licenses.accept(ids = ["' + APPLE_XCODE + '"])'),
        expect_contains("message names the agreement", UNACCEPTED, LICENSE_URL),
        expect_true("hubs are public", 'visibility = ["//visibility:public"]' in accepted and 'visibility = ["//visibility:public"]' in unaccepted),
    ]

apple_license_tests = load_tests(_checks)
