"""The repository rule that downloads the pinned Chromium headless shell for typescript_playwright_test, pinned in typescript/pins.json."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pinned")
load("//core:jammy_runtime.bzl", "jammy_deb_urls")
load(":closure.bzl", "CLOSURE_DIR", "chromium_closure")

visibility(["//..."])

def _chromium_impl(rctx):
    browser = "browsers/chromium_headless_shell-" + rctx.attr.revision
    fetch_pinned(
        rctx,
        urls = rctx.attr.urls,
        output = browser,
        sha256 = rctx.attr.sha256,
        type = "zip",
    )
    rctx.file(browser + "/INSTALLATION_COMPLETE", "")
    pins = json.decode(rctx.read(Label("//typescript:pins.json")))
    deb_closure(rctx, jammy_deb_urls, chromium_closure(pins, rctx.attr.platform), CLOSURE_DIR)
    rctx.file("BUILD.bazel", "\n".join([
        "filegroup(",
        '    name = "browsers",',
        '    srcs = glob(["browsers/**"]),',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "closure",',
        '    srcs = glob(["%s/**"], allow_empty = True),' % CLOSURE_DIR,
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "marker",',
        '    srcs = ["%s/INSTALLATION_COMPLETE"],' % browser,
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ]))
    return rctx.repo_metadata(reproducible = True)

chromium_repo = repository_rule(
    implementation = _chromium_impl,
    attrs = {
        "platform": attr.string(mandatory = True),
        "revision": attr.string(mandatory = True),
        "sha256": attr.string(mandatory = True),
        "urls": attr.string_list(mandatory = True),
    },
)
