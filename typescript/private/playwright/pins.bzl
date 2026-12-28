"""Playwright and Chromium pins of typescript_playwright_test; the data is in typescript/pins.json."""

load("@dx_pins_data//:dx_playwright.bzl", "DATA")
load("//core:cells.bzl", "compat_cases")
load("//core:platform_support.bzl", "lang_cells")

visibility(["//..."])

_PINS = DATA

PLAYWRIGHT_VERSION = _PINS["playwright"]

CHROMIUM_REVISION = _PINS["revision"]

CHROMIUM_VERSION = _PINS["version"]

def playwright_compatible_with():
    """Returns the target_compatible_with select that accepts only the platforms typescript/lang.json lists."""
    return select(compat_cases([Label("@dx_playwright_chromium//:" + platform) for platform in lang_cells("typescript")], "typescript"))
