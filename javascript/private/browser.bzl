"""The pinned Chromium that typescript_playwright_test and vitest browser tests run."""

load("//core:cells.bzl", "compat_cases")
load("//core:platform_support.bzl", "lang_cells")

visibility(["//javascript/...", "//typescript/..."])

CLOSURE_DIR = "closure"

BROWSER_DATA = [Label("@dx_playwright_chromium//:" + name) for name in ("browsers", "closure", "marker")]

def browser_env():
    """Returns the variables that tell a Node test where the browser is."""
    return {
        "DX_PLAYWRIGHT_CLOSURE_DIR": CLOSURE_DIR,
        "DX_PLAYWRIGHT_MARKER": "$(rlocationpath %s)" % Label("@dx_playwright_chromium//:marker"),
    }

def browser_compatible_with():
    """Returns the target_compatible_with select that accepts only the platforms typescript/lang.json lists."""
    return select(compat_cases([Label("@dx_playwright_chromium//:" + platform) for platform in lang_cells("typescript")], "typescript"))

def browser_test():
    """Returns what a vitest test needs to run in the browser."""
    return struct(no_copy = BROWSER_DATA, data = BROWSER_DATA + [Label("//javascript/private:browser_env")], env = browser_env(), target_compatible_with = browser_compatible_with())
