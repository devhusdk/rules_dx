"""Module extension for typescript/private/playwright."""

load("//core:repo.bzl", "hub_repo")
load("//javascript/private:browser.bzl", "CLOSURE_DIR")
load(":archives.bzl", "browser_repo")
load(":closure.bzl", "browser_closure")
load(":lock.bzl", "download_urls", "firefox_revision", "firefox_urls", "headless_shell", "locked_playwright", "supported_rejection")
load(":repos.bzl", "hub_build", "repository_name")

visibility(["//typescript/..."])

_from_lock = tag_class(
    doc = "Downloads the browsers of the playwright-core version that a pnpm lock names, instead of the ones rules_dx pins.",
    attrs = {
        "browsers": attr.string_list(doc = "The browsers to download for that version besides Chromium: \"firefox\"."),
        "lock": attr.label(mandatory = True, doc = "The pnpm-lock.yaml of the Node packages that run the browser."),
    },
)

def _downloads(module_ctx, urls, prefix):
    pending = {platform: module_ctx.download(url = urls[platform], output = prefix + platform + ".zip", block = False) for platform in urls}
    return {platform: {"sha256": pending[platform].wait().sha256, "urls": urls[platform]} for platform in urls}

def _locked_cells(module_ctx, playwright, platforms, firefox):
    known = module_ctx.facts.get(playwright.version)
    if (known and known["integrity"] == playwright.integrity and sorted(known["cells"].keys()) == platforms and
        (not firefox or "firefox_revision" in known)):
        return known
    module_ctx.download_and_extract(url = playwright.url, output = "playwright-core", integrity = playwright.integrity)
    browsers_json = module_ctx.read("playwright-core/package/browsers.json")
    shell = headless_shell(browsers_json)
    if shell == None:
        fail("playwright-core %s names no Chromium headless shell" % playwright.version)
    urls = {platform: download_urls(playwright.version, shell, platform) for platform in platforms}
    cells = _downloads(module_ctx, urls, "chromium-")
    found = {"cells": cells, "integrity": playwright.integrity, "revision": shell.revision}
    if firefox:
        revision = firefox_revision(browsers_json)
        if revision == None:
            fail("playwright-core %s names no Firefox" % playwright.version)
        urls = {platform: firefox_urls(revision, platform) for platform in platforms}
        for platform, download in _downloads(module_ctx, {platform: found_urls for platform, found_urls in urls.items() if found_urls}, "firefox-").items():
            cells[platform]["firefox"] = download
        found["firefox_revision"] = revision
    return found

def _playwright_impl(module_ctx):
    pins = json.decode(module_ctx.read(Label("//typescript:pins.json")))
    platforms = sorted(pins["cells"].keys())
    tags = [tag for module in module_ctx.modules if module.is_root for tag in module.tags.from_lock]
    if len(tags) > 1:
        fail("playwright.from_lock: one lock only, got " + ", ".join([str(tag.lock) for tag in tags]))
    chosen, facts, firefox, unfetched = pins, {}, True, ""
    if tags:
        lock = tags[0].lock
        unknown = [browser for browser in tags[0].browsers if browser != "firefox"]
        if unknown:
            fail("playwright.from_lock: browsers takes \"firefox\", got " + ", ".join(unknown))
        playwright = locked_playwright(module_ctx.read(lock))
        if playwright == None:
            fail("playwright.from_lock: %s installs no playwright-core" % lock)
        if playwright.version != pins["playwright"]:
            rejection = supported_rejection(playwright.version)
            if rejection:
                fail("playwright.from_lock: " + rejection)
            firefox = "firefox" in tags[0].browsers
            chosen = _locked_cells(module_ctx, playwright, platforms, firefox)
            facts = {playwright.version: chosen}
            if not firefox:
                unfetched = ("add browsers = [\"firefox\"] to playwright.from_lock in MODULE.bazel, " +
                             "to download the Firefox of playwright-core " + playwright.version)
    for platform in platforms:
        cell = chosen["cells"][platform]
        browser_repo(
            closure = CLOSURE_DIR,
            name = repository_name("chromium", platform),
            folder = "chromium_headless_shell-" + chosen["revision"],
            packages = json.encode(browser_closure("chromium", platform)),
            sha256 = cell["sha256"],
            urls = cell["urls"],
        )
    firefox_platforms = [platform for platform in platforms if "firefox" in pins["cells"][platform]]
    for platform in firefox_platforms:
        if firefox:
            cell = chosen["cells"][platform]["firefox"]
            browser_repo(
                closure = CLOSURE_DIR,
                name = repository_name("firefox", platform),
                folder = "firefox-" + chosen["firefox_revision"],
                packages = json.encode(browser_closure("firefox", platform)),
                sha256 = cell["sha256"],
                urls = cell["urls"],
            )
        else:
            browser_repo(closure = CLOSURE_DIR, name = repository_name("firefox", platform), missing = unfetched)
    hub_repo(name = "dx_playwright_chromium", files = {"BUILD.bazel": hub_build("chromium", platforms)})
    hub_repo(name = "dx_playwright_firefox", files = {"BUILD.bazel": hub_build("firefox", firefox_platforms)})
    return module_ctx.extension_metadata(facts = facts, reproducible = True)

playwright = module_extension(
    implementation = _playwright_impl,
    tag_classes = {"from_lock": _from_lock},
)
