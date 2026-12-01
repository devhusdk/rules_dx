"""Host coverage tests for the pinned Firefox hub."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/private:pins_data.bzl", "DATA")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load(":repos.bzl", "artifact_errors", "hub_build")

def repos_tests(name):
    """Declares the Firefox pin and hub tests."""
    pins = DATA["dx_firefox"]
    hub = hub_build(pins)
    starlark_test(
        name = name,
        size = "small",
        mode = "unit",
        checks = [
            expect_equal("every pinned cell is ready to download", artifact_errors(pins), []),
            expect_equal("every rules_dx host has a pinned Firefox", [host for host in HOST_PLATFORMS if host not in pins["cells"]], []),
            expect_equal("the hub routes every rules_dx host", [host for host in HOST_PLATFORMS if '":%s": ' % host not in hub], []),
        ],
    )
