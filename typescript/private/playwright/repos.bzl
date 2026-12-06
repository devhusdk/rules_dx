"""Chromium headless shell for typescript_playwright_test, pinned in typescript/pins.json."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pinned")
load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:jammy_runtime.bzl", "jammy_deb_urls")
load("//core:platform_key.bzl", "platform_constraints")
load(":closure.bzl", "CLOSURE_DIR", "chromium_closure")

visibility(["//..."])

def repository_name(platform):
    """Returns the repository name one platform's Chromium is fetched into."""
    return "dx_playwright_chromium_" + platform

def hub_build(platforms):
    """Returns the hub BUILD file selecting one Chromium per platform."""
    platforms = sorted(platforms)
    no_match = ("typescript_playwright_test has no pinned Chromium for this platform; " +
                "supported: " + ", ".join(platforms) +
                ". Windows is not supported.")
    lines = [render_config_settings({platform: platform_constraints(platform) for platform in platforms}, visibility = ["//visibility:public"])]
    for target, source in (("browsers", "browsers"), ("closure", "closure"), ("marker", "marker")):
        actual = render_select([(":" + platform, "@%s//:%s" % (repository_name(platform), source)) for platform in platforms], no_match_error = no_match)
        lines += ["", "alias(", '    name = "%s",' % target, "    actual = %s," % actual, '    visibility = ["//visibility:public"],', ")"]
    return "\n".join(lines) + "\n"

def _chromium_impl(rctx):
    browser = "browsers/chromium_headless_shell-" + rctx.attr.revision
    fetch_pinned(
        rctx,
        urls = rctx.attr.urls,
        output = browser,
        sha256 = rctx.attr.sha256,
        canonical_id = " ".join(rctx.attr.urls),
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
