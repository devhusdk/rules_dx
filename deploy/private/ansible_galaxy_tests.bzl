"""Unit tests for the Ansible Galaxy publisher."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":validate_ansible_galaxy.bzl", "ansible_galaxy_name_error", "ansible_galaxy_server_url_error", "ansible_galaxy_version_error")

visibility("private")

def ansible_galaxy_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "ansible_galaxy_name_error accepts namespace.name",
                ansible_galaxy_name_error("dx.demo_1"),
                "",
            ),
            expect_equal(
                "ansible_galaxy_name_error rejects a name with no namespace",
                ansible_galaxy_name_error("demo"),
                "ansible_galaxy_deploy: invalid collection name 'demo': want namespace.name (for example 'dx.demo')",
            ),
            expect_equal(
                "ansible_galaxy_name_error rejects uppercase",
                ansible_galaxy_name_error("dx.Demo"),
                "ansible_galaxy_deploy: invalid collection name 'Demo': want only [a-z0-9_] in each part",
            ),
            expect_equal(
                "ansible_galaxy_version_error accepts a version",
                ansible_galaxy_version_error("1.0.0"),
                "",
            ),
            expect_equal(
                "ansible_galaxy_server_url_error rejects plain http",
                ansible_galaxy_server_url_error("http://galaxy.invalid/"),
                "ansible_galaxy_deploy: invalid server_url 'http://galaxy.invalid/': want an https URL",
            ),
        ],
    )
