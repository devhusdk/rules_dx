"""Module extension for typescript/private/playwright."""

load("//core:repo.bzl", "hub_repo")
load("//javascript/private:browser.bzl", "CLOSURE_DIR")
load(":archives.bzl", "chromium_repo")
load(":closure.bzl", "chromium_closure")
load(":lock.bzl", "download_urls", "headless_shell", "locked_playwright", "supported_rejection")
load(":repos.bzl", "hub_build", "repository_name")

visibility(["//typescript/..."])

_from_lock = tag_class(
    doc = "Downloads the Chromium of the playwright-core version that a pnpm lock names, instead of the one rules_dx pins.",
    attrs = {"lock": attr.label(mandatory = True, doc = "The pnpm-lock.yaml of the Node packages that run the browser.")},
)

def _locked_cells(module_ctx, playwright, platforms):
    known = module_ctx.facts.get(playwright.version)
    if known and known["integrity"] == playwright.integrity and sorted(known["cells"].keys()) == platforms:
        return known
    module_ctx.download_and_extract(url = playwright.url, output = "playwright-core", integrity = playwright.integrity)
    shell = headless_shell(module_ctx.read("playwright-core/package/browsers.json"))
    if shell == None:
        fail("playwright-core %s names no Chromium headless shell" % playwright.version)
    urls = {platform: download_urls(playwright.version, shell, platform) for platform in platforms}
    downloads = {platform: module_ctx.download(url = urls[platform], output = platform + ".zip", block = False) for platform in platforms}
    return {
        "cells": {platform: {"sha256": downloads[platform].wait().sha256, "urls": urls[platform]} for platform in platforms},
        "integrity": playwright.integrity,
        "revision": shell.revision,
    }

def _playwright_impl(module_ctx):
    pins = json.decode(module_ctx.read(Label("//typescript:pins.json")))
    platforms = sorted(pins["cells"].keys())
    locks = [tag.lock for module in module_ctx.modules if module.is_root for tag in module.tags.from_lock]
    if len(locks) > 1:
        fail("playwright.from_lock: one lock only, got " + ", ".join([str(lock) for lock in locks]))
    chosen, facts = pins, {}
    if locks:
        playwright = locked_playwright(module_ctx.read(locks[0]))
        if playwright == None:
            fail("playwright.from_lock: %s installs no playwright-core" % locks[0])
        if playwright.version != pins["playwright"]:
            rejection = supported_rejection(playwright.version)
            if rejection:
                fail("playwright.from_lock: " + rejection)
            chosen = _locked_cells(module_ctx, playwright, platforms)
            facts = {playwright.version: chosen}
    for platform in platforms:
        cell = chosen["cells"][platform]
        chromium_repo(
            closure = CLOSURE_DIR,
            name = repository_name(platform),
            packages = json.encode(chromium_closure(platform)),
            revision = chosen["revision"],
            sha256 = cell["sha256"],
            urls = cell["urls"],
        )
    hub_repo(name = "dx_playwright_chromium", files = {"BUILD.bazel": hub_build(platforms)})
    return module_ctx.extension_metadata(facts = facts, reproducible = True)

playwright = module_extension(
    implementation = _playwright_impl,
    tag_classes = {"from_lock": _from_lock},
)
