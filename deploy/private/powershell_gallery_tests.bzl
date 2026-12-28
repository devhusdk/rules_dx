"""Unit tests for the PowerShell Gallery publisher."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":validate_powershell_gallery.bzl", "powershell_gallery_name_error", "powershell_gallery_version_error")

visibility("private")

def powershell_gallery_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "powershell_gallery_name_error accepts a dotted module name",
                powershell_gallery_name_error("Dx.Demo-1"),
                "",
            ),
            expect_equal(
                "powershell_gallery_name_error rejects name characters",
                powershell_gallery_name_error("Dx;rm"),
                "powershell_gallery_deploy: invalid module name 'Dx;rm': want only [A-Za-z0-9_.-]",
            ),
            expect_equal(
                "powershell_gallery_version_error accepts a prerelease",
                powershell_gallery_version_error("1.2.3-beta1"),
                "",
            ),
            expect_equal(
                "powershell_gallery_version_error rejects spaces",
                powershell_gallery_version_error("1 0"),
                "powershell_gallery_deploy: invalid version '1 0': want only [A-Za-z0-9._-+]",
            ),
        ],
    )
