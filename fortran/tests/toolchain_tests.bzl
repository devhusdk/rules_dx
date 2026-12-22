"""Fortran pin and lock hub tests."""

load("//core/testing:defs.bzl", "expect_contains", "load_tests")
load("//fortran/private/lock:hub.bzl", fpm_build_file = "build_file")
load("//fortran/private/toolchain:pins.bzl", "FLANG_RT", "FLANG_VERSION")

visibility("private")

def _checks():
    return [
        expect_contains("fpm packages link their locked dependencies", fpm_build_file({"deps": ["stdlib"], "name": "app"}), '["//stdlib"]'),
        expect_contains("fpm packages glob one pattern per Fortran extension", fpm_build_file({"name": "app"}), '"src/**/*." + ext for ext in FORTRAN_EXTENSIONS'),
        expect_contains("flang-rt prefix names the flang version", FLANG_RT["strip_prefix"], FLANG_VERSION),
    ]

fortran_metadata_tests = load_tests(_checks)
