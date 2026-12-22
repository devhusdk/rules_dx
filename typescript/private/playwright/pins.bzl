"""Playwright and Chromium pins of typescript_playwright_test; the data is in typescript/pins.json."""

load("//core:cells.bzl", "compat_cases")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/pins:dx_playwright.bzl", "DATA")

visibility(["//..."])

_PINS = DATA

PLAYWRIGHT_VERSION = _PINS["playwright"]

CHROMIUM_REVISION = _PINS["revision"]

CHROMIUM_VERSION = _PINS["version"]

ARTIFACTS = {platform: struct(constraints = platform_constraints(platform)) for platform in _PINS["cells"]}

def playwright_compatible_with():
    """Returns the target_compatible_with select that accepts only platforms with a pinned Chromium."""
    return select(compat_cases([Label("@dx_playwright_chromium//:" + platform) for platform in sorted(ARTIFACTS.keys())], "typescript_playwright"))
