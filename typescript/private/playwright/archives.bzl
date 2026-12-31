"""The repository rule that downloads one Playwright browser and, on Linux, the libraries it loads."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pinned")

visibility(["//..."])

_REPLACED = 'export LD_LIBRARY_PATH="${MYDIR}/lib:${MYDIR}/sys/lib"'
_EXTENDED = 'export LD_LIBRARY_PATH="${MYDIR}/lib:${MYDIR}/sys/lib${DX_PLAYWRIGHT_CLOSURE:+:${DX_PLAYWRIGHT_CLOSURE}}"'
_EGL_VENDOR = "libEGL_mesa.so.0"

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
    for path in rctx.attr.unused:
        if not rctx.delete(browser + "/" + path):
            fail("the browser archive has no {}".format(path))
    for path in rctx.attr.library_path_scripts:
        script = rctx.read(browser + "/" + path)
        if _REPLACED not in script:
            fail("{} no longer sets LD_LIBRARY_PATH the way rules_dx extends".format(path))
        rctx.file(browser + "/" + path, script.replace(_REPLACED, _EXTENDED), executable = True)
    packages = [struct(**package) for package in json.decode(rctx.attr.packages)]
    deb_closure(rctx, lambda package: package.urls, packages, rctx.attr.closure)
    if any([_EGL_VENDOR in package.libraries for package in packages]):
        rctx.file(rctx.attr.closure + "/egl/mesa.json", json.encode({"file_format_version": "1.0.0", "ICD": {"library_path": _EGL_VENDOR}}), executable = False)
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

browser_repo = repository_rule(
    implementation = _browser_impl,
    attrs = {
        "closure": attr.string(mandatory = True, doc = "The directory the libraries of the packages go to."),
        "folder": attr.string(doc = "The directory Playwright looks for this browser in."),
        "library_path_scripts": attr.string_list(doc = "Launch scripts of the browser that must add DX_PLAYWRIGHT_CLOSURE to the library path they set."),
        "missing": attr.string(doc = "Why there is nothing to download; the fetch fails with it."),
        "packages": attr.string(doc = "JSON list of the .deb packages the browser loads libraries from."),
        "sha256": attr.string(),
        "unused": attr.string_list(doc = "Parts of the archive that are not run and not kept."),
        "urls": attr.string_list(),
    },
)
