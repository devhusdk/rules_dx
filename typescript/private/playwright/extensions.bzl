"""Module extension for typescript/private/playwright."""

load("//core:repo.bzl", "hub_repo")
load("//javascript/private:browser.bzl", "CLOSURE_DIR")
load(":archives.bzl", "browser_repo")
load(":closure.bzl", "browser_closure")
load(":lock.bzl", "download_urls", "engine_revision", "engine_urls", "headless_shell", "locked_playwright", "supported_rejection")
load(":repos.bzl", "hub_build", "repository_name")

visibility(["//typescript/..."])

_OPTIONAL = ["firefox", "webkit"]

_from_lock = tag_class(
    doc = "Downloads the browsers of the playwright-core version that a pnpm lock names, instead of the ones rules_dx pins.",
    attrs = {
        "browsers": attr.string_list(doc = "The browsers to download for that version besides Chromium: \"firefox\" and \"webkit\"."),
        "lock": attr.label(mandatory = True, doc = "The pnpm-lock.yaml of the Node packages that run the browser."),
    },
)

def _downloads(module_ctx, urls, prefix):
    pending = {platform: module_ctx.download(url = urls[platform], output = prefix + platform + ".zip", block = False) for platform in urls}
    return {platform: {"sha256": pending[platform].wait().sha256, "urls": urls[platform]} for platform in urls}

def _locked_cells(module_ctx, playwright, platforms, browsers):
    known = module_ctx.facts.get(playwright.version)
    if (known and known["integrity"] == playwright.integrity and sorted(known["cells"].keys()) == platforms and
        all([engine + "_revision" in known for engine in browsers])):
        return known
    module_ctx.download_and_extract(url = playwright.url, output = "playwright-core", integrity = playwright.integrity)
    browsers_json = module_ctx.read("playwright-core/package/browsers.json")
    shell = headless_shell(browsers_json)
    if shell == None:
        fail("playwright-core %s names no Chromium headless shell" % playwright.version)
    urls = {platform: download_urls(playwright.version, shell, platform) for platform in platforms}
    cells = _downloads(module_ctx, urls, "chromium-")
    found = {"cells": cells, "integrity": playwright.integrity, "revision": shell.revision}
    for engine in browsers:
        revision = engine_revision(browsers_json, engine)
        if revision == None:
            fail("playwright-core %s names no %s" % (playwright.version, engine))
        urls = {platform: engine_urls(engine, revision, platform) for platform in platforms}
        for platform, download in _downloads(module_ctx, {platform: found_urls for platform, found_urls in urls.items() if found_urls}, engine + "-").items():
            cells[platform][engine] = download
        found[engine + "_revision"] = revision
    return found

def _playwright_impl(module_ctx):
    pins = json.decode(module_ctx.read(Label("//typescript:pins.json")))
    platforms = sorted(pins["cells"].keys())
    tags = [tag for module in module_ctx.modules if module.is_root for tag in module.tags.from_lock]
    if len(tags) > 1:
        fail("playwright.from_lock: one lock only, got " + ", ".join([str(tag.lock) for tag in tags]))
    chosen, facts, browsers, unfetched = pins, {}, _OPTIONAL, {}
    if tags:
        lock = tags[0].lock
        unknown = [browser for browser in tags[0].browsers if browser not in _OPTIONAL]
        if unknown:
            fail("playwright.from_lock: browsers takes \"firefox\" and \"webkit\", got " + ", ".join(unknown))
        playwright = locked_playwright(module_ctx.read(lock))
        if playwright == None:
            fail("playwright.from_lock: %s installs no playwright-core" % lock)
        if playwright.version != pins["playwright"]:
            rejection = supported_rejection(playwright.version)
            if rejection:
                fail("playwright.from_lock: " + rejection)
            browsers = [engine for engine in _OPTIONAL if engine in tags[0].browsers]
            chosen = _locked_cells(module_ctx, playwright, platforms, browsers)
            facts = {playwright.version: chosen}
            unfetched = {
                engine: ("add \"%s\" to the browsers of playwright.from_lock in MODULE.bazel, " % engine +
                         "to download it for playwright-core " + playwright.version)
                for engine in _OPTIONAL
                if engine not in browsers
            }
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
    hub_repo(name = "dx_playwright_chromium", files = {"BUILD.bazel": hub_build("chromium", platforms)})
    for engine in _OPTIONAL:
        engine_platforms = [platform for platform in platforms if engine in pins["cells"][platform]]
        for platform in engine_platforms:
            if engine in unfetched:
                browser_repo(closure = CLOSURE_DIR, name = repository_name(engine, platform), missing = unfetched[engine])
                continue
            cell = chosen["cells"][platform][engine]
            headless_webkit = engine == "webkit" and platform.startswith("linux_")
            browser_repo(
                closure = CLOSURE_DIR,
                name = repository_name(engine, platform),
                folder = engine + "-" + chosen[engine + "_revision"],
                library_path_scripts = ["minibrowser-wpe/MiniBrowser"] if headless_webkit else [],
                packages = json.encode(browser_closure(engine, platform)),
                sha256 = cell["sha256"],
                unused = ["minibrowser-gtk"] if headless_webkit else [],
                urls = cell["urls"],
            )
        hub_repo(name = "dx_playwright_" + engine, files = {"BUILD.bazel": hub_build(engine, engine_platforms)})
    return module_ctx.extension_metadata(facts = facts, reproducible = True)

playwright = module_extension(
    implementation = _playwright_impl,
    tag_classes = {"from_lock": _from_lock},
)
