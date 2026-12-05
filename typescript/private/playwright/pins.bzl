"""Playwright and Chromium pins of typescript_playwright_test; the data is in typescript/pins.json."""

load("//core/private:pins_data.bzl", "DATA")
load("//core:platform_key.bzl", "platform_constraints")

visibility(["//..."])

_PINS = DATA["dx_playwright"]

PLAYWRIGHT_VERSION = _PINS["playwright"]

CHROMIUM_REVISION = _PINS["revision"]

CHROMIUM_VERSION = _PINS["version"]

ARTIFACTS = {platform: struct(constraints = platform_constraints(platform)) for platform in _PINS["cells"]}

def playwright_compatible_with():
    """Returns the target_compatible_with select that accepts only platforms with a pinned Chromium."""
    cases = {Label("@dx_playwright_chromium//:" + platform): [] for platform in sorted(ARTIFACTS.keys())}
    return select(cases | {"//conditions:default": [Label("@platforms//:incompatible")]})
