"""Checks the Xcode the apple.xcode tag selects and what the resolved Xcode builds for."""

load("//apple/private/bundle:validate.bzl", "sdk_errors")
load("//apple/private/xcode:repos.bzl", "selected_xcode")
load("//apple/private/xcode:version.bzl", "version_matches")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

visibility("private")

def _module(name, versions = [], is_root = False):
    return struct(
        name = name,
        is_root = is_root,
        tags = struct(xcode = [struct(version = version) for version in versions]),
    )

def _selected(root_versions, dependency_versions = []):
    return selected_xcode([
        _module("app", root_versions, is_root = True),
        _module("rules_dx", dependency_versions),
    ], "16.4")

def _checks():
    return [
        expect_equal("no tag selects the default", _selected([]), ("16.4", "")),
        expect_equal("the root tag replaces the default", _selected(["26.1"]), ("26.1", "")),
        expect_equal("a dependency cannot select the Xcode", _selected([], ["26.1"]), ("", "apple: xcode comes from module 'rules_dx'; only the root module may call apple.xcode")),
        expect_equal("a dependency cannot add to the root tag", _selected(["26.1"], ["26.1"]), ("", "apple: xcode comes from module 'rules_dx'; only the root module may call apple.xcode")),
        expect_equal("two tags fail", _selected(["16.4", "26.1"]), ("", "apple: call apple.xcode at most once")),
        expect_equal("a freeform version fails", _selected(["latest"]), ("", "apple: xcode version 'latest' is not a dotted version such as 16.4")),
        expect_equal("an empty version fails", _selected([""]), ("", "apple: xcode version '' is not a dotted version such as 16.4")),
        expect_equal("a build number after the version matches", version_matches("16.4", "16.4.0.16F6"), True),
        expect_equal("missing components are zero", version_matches("16.0", "16"), True),
        expect_equal("another minor version does not match", version_matches("16.4", "16.2.0.16C5032a"), False),
        expect_equal("the SDK version itself is clean", sdk_errors("apple_ios_app", "ios", "18.5", "18.5", "16.4"), []),
        expect_equal("a version below the SDK is clean", sdk_errors("apple_ios_app", "ios", "17.0", "18.5", "16.4"), []),
        expect_equal("a version above the SDK fails", sdk_errors("apple_ios_app", "ios", "18.10", "18.5", "16.4"), ["apple_ios_app: min_os ios 18.10 is newer than the SDK 18.5 of Xcode 16.4"]),
    ]

apple_xcode_tests = load_tests(_checks)
