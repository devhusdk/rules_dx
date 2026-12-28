"""Unit tests for the Bicep registry publisher."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":validate_bicep_registry.bzl", "bicep_registry_host_error", "bicep_registry_repository_error", "bicep_registry_version_error")

visibility("private")

def bicep_registry_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "bicep_registry_host_error accepts a host with a port",
                bicep_registry_host_error("localhost:5000"),
                "",
            ),
            expect_equal(
                "bicep_registry_host_error rejects a URL",
                bicep_registry_host_error("https://dx.invalid"),
                "bicep_registry_deploy: invalid registry 'https://dx.invalid': want only [A-Za-z0-9.-:], with no https:// and no path",
            ),
            expect_equal(
                "bicep_registry_repository_error accepts a nested path",
                bicep_registry_repository_error("bicep/modules/storage"),
                "",
            ),
            expect_equal(
                "bicep_registry_repository_error rejects a trailing slash",
                bicep_registry_repository_error("bicep/"),
                "bicep_registry_deploy: invalid module path 'bicep/': want no empty segment",
            ),
            expect_equal(
                "bicep_registry_repository_error rejects uppercase",
                bicep_registry_repository_error("Storage"),
                "bicep_registry_deploy: invalid module path 'Storage': want only [a-z0-9._-/]",
            ),
            expect_equal(
                "bicep_registry_version_error rejects a plus",
                bicep_registry_version_error("1.0.0+1"),
                "bicep_registry_deploy: invalid version '1.0.0+1': want only [A-Za-z0-9_.-]",
            ),
        ],
    )
