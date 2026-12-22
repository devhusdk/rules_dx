"""Unit tests for the dev hub shim generator."""

load("//core/testing:defs.bzl", "expect_contains", "expect_true", "load_tests")
load("//javascript/private:dev_hub.bzl", "dev_hub_defs")

visibility(["//..."])

def _checks():
    forward = dev_hub_defs("dx_npm", True)
    stub = dev_hub_defs("dx_npm", False)
    return [
        expect_contains("forward loads the hub", forward, 'load("@dx_npm//:defs.bzl", _npm_link_all_packages = "npm_link_all_packages")'),
        expect_contains("forward re-exports the macro", forward, "npm_link_all_packages = _npm_link_all_packages"),
        expect_true("stub never loads the hub", "load(" not in stub and "@dx_npm//" not in stub),
        expect_contains("stub accepts every argument", stub, 'def npm_link_all_packages(name = "node_modules", **kwargs):'),
    ]

dev_hub_tests = load_tests(_checks)
