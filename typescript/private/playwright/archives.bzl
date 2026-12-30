"""The repository rule that downloads one Playwright browser and, on Linux, the libraries it loads."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pinned")
load("//javascript/private:browser.bzl", "CLOSURE_DIR")

visibility(["//..."])

def _browser_impl(rctx):
    if rctx.attr.missing:
        fail(rctx.attr.missing)
    browser = "browsers/" + rctx.attr.folder
    fetch_pinned(
        rctx,
        urls = rctx.attr.urls,
        output = browser,
        sha256 = rctx.attr.sha256,
        type = "zip",
    )
    rctx.file(browser + "/INSTALLATION_COMPLETE", "")
    packages = [struct(**package) for package in json.decode(rctx.attr.packages)]
    deb_closure(rctx, lambda package: package.urls, packages, CLOSURE_DIR)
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

browser_repo = repository_rule(
    implementation = _browser_impl,
    attrs = {
        "folder": attr.string(doc = "The directory Playwright looks for this browser in."),
        "missing": attr.string(doc = "Why there is nothing to download; the fetch fails with it."),
        "packages": attr.string(doc = "JSON list of the .deb packages the browser loads libraries from."),
        "sha256": attr.string(),
        "urls": attr.string_list(),
    },
)
