"""Shared helpers for the web component languages."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("@bazel_skylib//rules:copy_file.bzl", "copy_file")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//cli/web_server:server.bzl", "javascript_web_server")
load("//javascript:defs.bzl", "javascript_test")
load("//tools/testing:rebuilt_identical.bzl", "rebuilt_identical_test")

visibility(["//astro/tests/fixtures/app", "//mdx/tests/fixtures/app", "//svelte/tests/fixtures/app", "//vue/tests/fixtures/app"])

def dx_web_app_logo(name = "logo"):
    """Places the shared web app logo at src/assets/logo.png in the calling package."""
    copy_file(
        name = name,
        src = Label("//tools/testing:web_app_logo.png"),
        out = "src/assets/logo.png",
        testonly = False,
    )

def dx_web_app(build, library, library_srcs, srcs, tests, size, library_name = "components", library_deps = None, client_test = False, **kwargs):
    """Declares the web app fixture and its tests, which run the built app as Node reads it, without Jest's Babel transform."""
    dx_web_app_logo()
    if client_test:
        copy_file(
            name = "site_client_src",
            src = Label("//tools/testing:web_app_site_client.test.js"),
            out = "site_client.test.js",
        )
        tests = dict(tests)
        tests["site_client.test.js"] = [
            ":site",
            "//:node_modules/jest-environment-jsdom",
        ]
    library(
        name = library_name,
        srcs = library_srcs,
        deps = library_deps,
    )
    build(
        name = "site",
        srcs = srcs + [":logo"],
        node_modules = "//:node_modules",
        **kwargs,
    )
    for built in ["site", "site_ssr"] if kwargs.get("ssr_entry") else ["site"]:
        rebuilt_identical_test(
            name = built + "_rebuilt_identical_test",
            size = size,
            targets = [":" + built],
            target_compatible_with = ["@platforms//os:linux"],
        )
    javascript_web_server(
        name = "serve",
        app = ":site",
    )
    write_file(
        name = "jest_config",
        testonly = True,
        out = "web_app.jest.json",
        content = [json.encode({"transform": {}}), ""],
    )
    for src, data in tests.items():
        if not src.endswith(".test.js"):
            fail("dx_web_app tests keys must end in .test.js, got %r" % src)
        javascript_test(
            name = src[:-len(".test.js")] + "_test",
            size = size,
            srcs = [src],
            config = ":jest_config",
            data = data,
            node_modules = "//:node_modules",
            node_options = ["--experimental-vm-modules"],
            package_json = "//:package_json",
        )
    build_test(
        name = "app_build_test",
        size = size,
        targets = [
            ":" + library_name,
            ":serve",
            ":site",
        ],
    )
