"""The pinned browsers that typescript_playwright_test and vitest browser tests run."""

load("//core:cells.bzl", "compat_cases")
load("//core:platform_support.bzl", "lang_cells")

visibility(["//javascript/...", "//typescript/..."])

CLOSURE_DIR = "closure"

_ENGINES = ["chromium", "firefox", "webkit"]

def _browser_label(engine, name):
    return Label("@dx_playwright_%s//:%s" % (engine, name))

def browser_data(engines):
    """Returns the files of the named browsers."""
    unknown = [engine for engine in engines if engine not in _ENGINES]
    if unknown:
        fail("browsers: rules_dx runs %s, got %s" % (", ".join(_ENGINES), ", ".join(unknown)))
    return [_browser_label(engine, name) for engine in engines for name in ("browsers", "closure", "marker")]

def browser_env(engines):
    """Returns the variables that tell a Node test where its browsers are."""
    return {
        "DX_PLAYWRIGHT_CLOSURE_DIR": CLOSURE_DIR,
        "DX_PLAYWRIGHT_MARKERS": " ".join(["$(rlocationpath %s)" % _browser_label(engine, "marker") for engine in engines]),
    }

def browser_compatible_with():
    """Returns the target_compatible_with select that accepts only the platforms typescript/lang.json lists."""
    return select(compat_cases([Label("@dx_playwright_chromium//:" + platform) for platform in lang_cells("typescript")], "typescript"))

def browser_test(engines):
    """Returns what a vitest test needs to run in the named browsers, or None for none."""
    if not engines:
        return None
    data = browser_data(engines)
    return struct(no_copy = data, data = data + [Label("//javascript/private:browser_env")], env = browser_env(engines), target_compatible_with = browser_compatible_with())
