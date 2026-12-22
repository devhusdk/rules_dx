"""Playwright and Chromium pins of typescript_playwright_test; the data is in typescript/pins.json."""

load("//core:cells.bzl", "compat_cases")
load("//core/pins:dx_playwright.bzl", "DATA")
load("//core/platforms:limits.bzl", "LIMITS")

visibility(["//..."])

_PINS = DATA

PLAYWRIGHT_VERSION = _PINS["playwright"]

CHROMIUM_REVISION = _PINS["revision"]

CHROMIUM_VERSION = _PINS["version"]

def playwright_compatible_with():
    """Returns the target_compatible_with select that accepts only the platforms typescript/lang.json lists for typescript_playwright."""
    return select(compat_cases([Label("@dx_playwright_chromium//:" + platform) for platform in LIMITS["typescript_playwright"]["platforms"]], "typescript_playwright"))
