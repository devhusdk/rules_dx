"""Playwright browser pins; the data is in typescript/pins.json."""

load("@dx_pins_data//:dx_playwright.bzl", "DATA")

visibility(["//..."])

_PINS = DATA

PLAYWRIGHT_VERSION = _PINS["playwright"]

CHROMIUM_REVISION = _PINS["revision"]

CHROMIUM_VERSION = _PINS["version"]

FIREFOX_REVISION = _PINS["firefox_revision"]

WEBKIT_REVISION = _PINS["webkit_revision"]
