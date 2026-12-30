"""The repository rule that downloads the pinned Chromium headless shell for typescript_playwright_test, pinned in typescript/pins.json."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pinned")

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
    packages = [struct(**package) for package in json.decode(rctx.attr.packages)]
    deb_closure(rctx, lambda package: package.urls, packages, rctx.attr.closure)
    rctx.file("BUILD.bazel", "\n".join([
        "filegroup(",
        '    name = "browsers",',
        '    srcs = glob(["browsers/**"]),',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
        "filegroup(",
        '    name = "closure",',
        '    srcs = glob(["%s/**"], allow_empty = True),' % rctx.attr.closure,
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
        "closure": attr.string(mandatory = True, doc = "The directory the libraries of the packages go to."),
        "packages": attr.string(mandatory = True, doc = "JSON list of the .deb packages the browser loads libraries from."),
        "revision": attr.string(mandatory = True),
        "sha256": attr.string(mandatory = True),
        "urls": attr.string_list(mandatory = True),
    },
)
