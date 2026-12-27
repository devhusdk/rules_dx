"""Shared helpers for the web component languages."""

load("@bazel_skylib//rules:copy_file.bzl", "copy_file")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//cli/web_server:server.bzl", "javascript_web_server")
load("//javascript:defs.bzl", "javascript_test")

visibility(["//astro/tests/fixtures/app", "//mdx/tests/fixtures/app", "//svelte/tests/fixtures/app", "//vue/tests/fixtures/app"])

def dx_web_app_logo(name = "logo"):
    """Places the shared web app logo at src/assets/logo.png in the calling package."""
    copy_file(
        name = name,
        src = Label("//tools/testing:web_app_logo.png"),
        out = "src/assets/logo.png",
        testonly = False,
    )

def dx_web_app(build, library, library_srcs, srcs, library_name = "components", library_deps = None, client_test = False, **kwargs):
    """Declares the web app fixture and the config of its tests, which run the built app as Node reads it, without Jest's Babel transform."""
    dx_web_app_logo()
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
    if client_test:
        copy_file(
            name = "site_client_src",
            src = Label("//tools/testing:web_app_site_client.test.js"),
            out = "site_client.test.js",
        )
        javascript_test(
            name = "site_client_test",
            size = "small",
            srcs = ["site_client.test.js"],
            config = ":jest_config",
            data = [
                ":site",
                "//:node_modules/jest-environment-jsdom",
            ],
            node_options = ["--experimental-vm-modules"],
        )
