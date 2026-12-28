"""Platform coverage tests for the pinned browser tools."""

load("@dx_langs//:langs.bzl", "LANGS")
load("@dx_pins_data//:dx_rust.bzl", "DATA")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//rust/private/toolchain:browser_pins.bzl", "BROWSER_TOOLS", "artifact_errors", "browser_platforms", "hub_build")

visibility("private")

def browser_pins_tests(name):
    """Declares the browser pin and hub tests."""
    checks = [
        expect_equal("rust_wasm_bindgen_test runs on every platform of Rust", [platform for platform in LANGS["rust"]["platforms"] if platform not in browser_platforms(DATA)], []),
        expect_equal("a platform needs every tool", browser_platforms({"firefox": {"cells": {"a": {}, "b": {}}}, "geckodriver": {"cells": {"b": {}, "c": {}}}}), ["b"]),
    ]
    for tool in BROWSER_TOOLS:
        pins = DATA[tool]
        hub = hub_build(tool, pins)
        checks += [
            expect_equal("every pinned {} cell is ready to download".format(tool), artifact_errors(tool, pins), []),
            expect_equal("every rules_dx host has a pinned {}".format(tool), [host for host in HOST_PLATFORMS if host not in pins["cells"]], []),
            expect_equal("the {} hub routes every rules_dx host".format(tool), [host for host in HOST_PLATFORMS if '":%s": ' % host not in hub], []),
        ]
    starlark_test(name = name, size = "small", mode = "unit", checks = checks)
