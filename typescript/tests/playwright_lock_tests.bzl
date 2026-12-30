"""Tests for finding the Chromium headless shell of a pnpm lock's playwright-core."""

load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load("//typescript/private/playwright:lock.bzl", "download_urls", "headless_shell", "locked_playwright", "supported_rejection")

visibility("private")

def _versions_test_impl(ctx):
    env = unittest.begin(ctx)
    cases = [
        ("", None),
        ("packages:\n\n  left-pad@1.0.0:\n    resolution: {integrity: sha512-a}\n", None),
        ("packages:\n\n  playwright-core@1.9.0:\n    resolution: {integrity: sha512-a}\n\n  playwright-core@1.10.0:\n    resolution: {integrity: sha512-b}\n\nsnapshots:\n\n  playwright-core@1.10.0: {}\n", ("1.10.0", "sha512-b", "https://registry.npmjs.org/playwright-core/-/playwright-core-1.10.0.tgz")),
        ("packages:\r\n\r\n  /playwright-core@1.40.0:\r\n    resolution: {integrity: sha512-c, tarball: https://mirror/core.tgz}\r\n", ("1.40.0", "sha512-c", "https://mirror/core.tgz")),
    ]
    for lock, expected in cases:
        found = locked_playwright(lock)
        asserts.equals(env, expected, None if found == None else (found.version, found.integrity, found.url))
    return unittest.end(env)

def _downloads_test_impl(ctx):
    env = unittest.begin(ctx)
    shell = headless_shell(json.encode({"browsers": [{"name": "chromium-headless-shell", "revision": "7", "browserVersion": "9.0.1"}]}))
    chrome = "https://storage.googleapis.com/chrome-for-testing-public/9.0.1/"
    legacy = "https://cdn.playwright.dev/dbazure/download/playwright/builds/chromium/7/chromium-headless-shell-"
    cases = [
        ("1.57.0", "linux_x86_64", legacy + "linux.zip"),
        ("1.58.0", "linux_x86_64", chrome + "linux64/chrome-headless-shell-linux64.zip"),
        ("1.62.1", "linux_arm64", legacy + "linux-arm64.zip"),
        ("1.63.0-beta-1", "linux_arm64", chrome + "linux-arm64/chrome-headless-shell-linux-arm64.zip"),
        ("1.55.1", "macos_arm64", legacy + "mac-arm64.zip"),
        ("1.65.2", "windows_x86_64", chrome + "win64/chrome-headless-shell-win64.zip"),
    ]
    for version, platform, expected in cases:
        asserts.equals(env, expected, download_urls(version, shell, platform)[0])
    asserts.equals(env, None, headless_shell(json.encode({"browsers": []})))
    asserts.equals(env, None, supported_rejection("1.49.0"))
    asserts.true(env, supported_rejection("1.48.2") != None)
    return unittest.end(env)

_versions_test = unittest.make(_versions_test_impl)
_downloads_test = unittest.make(_downloads_test_impl)

def playwright_lock_tests(name):
    unittest.suite(name, _versions_test, _downloads_test)
